//! Surfaces that end somewhere and are known by two parameters: B-splines and helical ones. What the rest of the
//! kernel asks of them is the same for all, and worked out from where a point is and how it moves with the
//! parameters.
//!
//! The first and the last stretch of each parameter go on a little past the border, so that where two surfaces
//! meet at one, both cross it and Newton's method finds it.

use std::borrow::Cow;
use std::sync::Arc;

use crate::helical::Helical;
use crate::math::{Frame, V2, V3, v2};
use crate::nurbs::{Nurbs, NurbsCurve};
use crate::solid::{Bounds, Result};
use crate::surface::Surface;

/// How far past its border a surface goes on, as a part of the span there.
const BEYOND: f64 = 0.1;
/// Between two places that a search for the nearest one begins at, the surface turns no further than this. From
/// so near, Newton's method does not end in another valley.
const TURN: f64 = std::f64::consts::PI / 12.0;
/// A border of a surface: the direction whose parameter stands still on it, and whether at its end.
pub type Side = (usize, bool);
pub const SIDES: [Side; 4] = [(0, false), (0, true), (1, false), (1, true)];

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
pub(crate) struct Bend {
    pub uu: V3,
    pub uv: V3,
    pub vv: V3,
}

/// The stretches of each parameter in which the surface is smooth.
#[derive(Clone, Debug)]
pub(crate) struct Spans(pub [Vec<(f64, f64)>; 2]);

impl Spans {
    /// Where a parameter begins and ends.
    pub fn range(&self, dir: usize) -> (f64, f64) {
        (self.0[dir][0].0, self.0[dir][self.0[dir].len() - 1].1)
    }

    pub fn wide(&self, dir: usize) -> f64 {
        let (low, high) = self.range(dir);
        high - low
    }

    /// Which one a value is in.
    pub fn of(&self, dir: usize, t: f64) -> usize {
        let spans = &self.0[dir];
        if spans.len() == 1 { 0 } else { spans.partition_point(|(_, b)| *b <= t).min(spans.len() - 1) }
    }
}

/// A part of a surface where both parameters are in one stretch.
#[derive(Clone, Debug)]
struct Cell {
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

/// What makes a surface.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    Spline(Nurbs),
    Helical(Helical),
}

/// A surface of two parameters. Its normal is `du × dv`.
#[derive(Clone, Debug)]
pub struct FreeForm {
    shape: Shape,
    spans: Spans,
    /// All along v first.
    cells: Vec<Cell>,
    closed: [bool; 2],
    /// Which of its four borders are only a point.
    poles: [bool; 4],
    /// How far its parameters go on past each border.
    past: [f64; 4],
    /// Whether it turns back somewhere along u and along v, within so little that a search can step over it.
    sharp: [bool; 2],
    size: f64,
}

impl PartialEq for FreeForm {
    fn eq(&self, o: &FreeForm) -> bool {
        self.shape == o.shape
    }
}

impl From<Nurbs> for FreeForm {
    fn from(s: Nurbs) -> FreeForm {
        FreeForm::new(Shape::Spline(s))
    }
}

impl From<Nurbs> for Arc<FreeForm> {
    fn from(s: Nurbs) -> Arc<FreeForm> {
        Arc::new(s.into())
    }
}

impl FreeForm {
    fn new(shape: Shape) -> FreeForm {
        let (spans, size, bounds): (Spans, f64, Vec<Bounds>) = match &shape {
            Shape::Spline(s) => {
                let cells = s.spans().0[0].len() * s.spans().0[1].len();
                let size = Bounds::of(s.points().iter().copied()).size();
                (s.spans().clone(), size, (0..cells).map(|i| s.bounds(i)).collect())
            }
            Shape::Helical(s) => {
                let spans = s.spans();
                let along = || spans.0[1].iter();
                let bounds: Vec<Bounds> = spans.0[0].iter().flat_map(|u| along().map(|v| s.bounds(*u, *v))).collect();
                let size = bounds.iter().fold(Bounds::EMPTY, |all, b| all.join(b)).size();
                (spans, size, bounds)
            }
        };
        let cells = bounds.into_iter().map(|bounds| Cell { bounds, grid: [0; 2], seeds: Vec::new() }).collect();
        let mut out = FreeForm {
            shape,
            spans,
            cells,
            closed: [false; 2],
            poles: [false; 4],
            past: [0.0; 4],
            sharp: [false; 2],
            size,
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
        out
    }

    /// What a curve makes that goes along z of a frame, from one height to another, and turns about it by so much on
    /// every centimetre. The curve is as the frame has it.
    pub fn helical(frame: Frame, curve: NurbsCurve, turn: f64, from: f64, to: f64) -> Result<FreeForm> {
        Ok(FreeForm::new(Shape::Helical(Helical::new(frame, curve, turn, from, to)?)))
    }

    pub(crate) fn shape(&self) -> &Shape {
        &self.shape
    }

    /// It as a B-spline: itself, or one within 1e-7 cm of it.
    pub fn nurbs(&self) -> Result<Cow<'_, Nurbs>> {
        Ok(match &self.shape {
            Shape::Spline(s) => Cow::Borrowed(s),
            Shape::Helical(s) => Cow::Owned(s.nurbs()?),
        })
    }

    fn is_rational(&self) -> bool {
        match &self.shape {
            Shape::Spline(s) => s.is_rational(),
            Shape::Helical(s) => s.curve.is_rational(),
        }
    }

    /// Whether it is made of straight lines, and known for that in Fusion.
    pub(crate) fn is_ruled(&self) -> bool {
        match &self.shape {
            Shape::Spline(s) => s.degree().contains(&1),
            Shape::Helical(_) => false,
        }
    }

    /// Where a search for the nearest point can begin in a cell: closer together where it turns more. And whether
    /// it turns sharply.
    fn sown(&self, cell: usize) -> ([usize; 2], Vec<Seed>, [bool; 2]) {
        const LOOKS: usize = 8;
        let n = self.spans.0[1].len();
        let spans = [self.spans.0[0][cell / n], self.spans.0[1][cell % n]];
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
        self.spans.range(dir)
    }

    fn wide(&self, dir: usize) -> f64 {
        self.spans.wide(dir)
    }

    /// The stretches of a parameter with one polynomial each.
    pub fn spans(&self, dir: usize) -> &[(f64, f64)] {
        &self.spans.0[dir]
    }

    /// The parameter that does not change on a border.
    pub fn end(&self, side: Side) -> f64 {
        let (low, high) = self.range(side.0);
        if side.1 { high } else { low }
    }

    /// How far a parameter goes on past a border: not so far that the weights become others there.
    fn beyond(&self, side: Side) -> f64 {
        let spans = &self.spans.0[side.0];
        let (a, b) = if side.1 { spans[spans.len() - 1] } else { spans[0] };
        let (low, high) = self.range(1 - side.0);
        let weight = |t: f64, k: usize| {
            let along = low + (high - low) * k as f64 / 16.0;
            if side.0 == 0 { self.weight_at(t, along) } else { self.weight_at(along, t) }
        };
        let mut past = BEYOND * (b - a);
        while self.is_rational()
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

    pub fn at(&self, u: f64, v: f64) -> Spot {
        self.jet::<false>(u, v).0
    }

    fn weight_at(&self, u: f64, v: f64) -> f64 {
        match &self.shape {
            Shape::Spline(s) => s.heavy_at(u, v)[3],
            Shape::Helical(s) => s.weight(u),
        }
    }

    fn jet<const SECOND: bool>(&self, u: f64, v: f64) -> (Spot, Bend) {
        match &self.shape {
            Shape::Spline(s) => s.jet::<SECOND>(u, v),
            Shape::Helical(s) => s.jet(u, v),
        }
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
        let (first, last) = self.around(p);
        let along = self.spans.0[1].len();
        for cell in (0..self.spans.0[0].len()).flat_map(|i| i * along + first..=i * along + last) {
            let Cell { bounds, seeds, .. } = &self.cells[cell];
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

    /// The first and the last stretch along v that can have the nearest point to one.
    fn around(&self, p: V3) -> (usize, usize) {
        let n = self.spans.0[1].len();
        match &self.shape {
            Shape::Helical(s) if n > 4 => {
                let (low, high) = s.around(p);
                (self.spans.of(1, low), self.spans.of(1, high))
            }
            _ => (0, n - 1),
        }
    }

    /// The parameters of a place, if looking from there can find another point than the best one so far.
    fn sows(&self, p: V3, far: f64, cell: usize, k: usize, best: Option<&Spot>) -> Option<(f64, f64)> {
        let Cell { grid, seeds, .. } = &self.cells[cell];
        let n = self.spans.0[1].len();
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
        let (u, wide) = place(self.spans.0[0][cell / n], iu, grid[0]);
        let (v, high) = place(self.spans.0[1][cell % n], iv, grid[1]);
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
        let (dir, spans) = (1 - side.0, &self.spans.0[side.0]);
        let (a, b) = if side.1 { spans[spans.len() - 1] } else { spans[0] };
        let inside = self.end(side) + if side.1 { a - b } else { b - a } * 1e-3;
        let place = |t: f64, end: f64| if dir == 0 { (t, end) } else { (end, t) };
        let way = |t: f64| {
            let (u, v) = place(t, inside);
            (self.at(u, v).p - s.p).unit().dot(p - s.p)
        };
        let (low, high) = self.range(dir);
        let n = WAYS * self.spans.0[dir].len();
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
        let n = 8 * self.spans.0[1 - side.0].len();
        let at = |i: usize| low + (high - low) * i as f64 / n as f64;
        let far = |i: &usize| self.on_side(side, at(*i)).p.dist(p);
        let (first, last) = if side.0 == 0 { self.around(p) } else { (0, n / 8 - 1) };
        let first = (8 * first..=8 * last + 8).min_by(|i, j| far(i).total_cmp(&far(j))).unwrap_or(0);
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
    pub fn moved(&self, by: &Frame) -> FreeForm {
        match &self.shape {
            Shape::Spline(s) => s.moved(by).into(),
            Shape::Helical(s) => FreeForm::new(Shape::Helical(s.moved(by))),
        }
    }

    /// Whether two surfaces are the same where one lies over the other, and if so whether their
    /// normals agree. They can end in other places and have other parameters.
    pub fn same(&self, other: &FreeForm, near: f64) -> Option<bool> {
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

    /// What it winds about, if it does.
    pub(crate) fn axis(&self) -> Option<V3> {
        let Shape::Helical(s) = &self.shape else { return None };
        Some(s.frame.z)
    }

    /// What it turns about and how far it is from that, if it is round its axis.
    pub(crate) fn round(&self) -> Option<(&Helical, f64)> {
        let Shape::Helical(s) = &self.shape else { return None };
        Some((s, s.radius()?))
    }

    /// Whether all of another surface lies on this one.
    pub fn covers(&self, other: &FreeForm, near: f64) -> bool {
        (0..121).all(|i| {
            let at = |dir: usize, k: usize| other.range(dir).0 + other.wide(dir) * k as f64 / 10.0;
            let p = other.at(at(0, i / 11), at(1, i % 11)).p;
            self.foot(p, None).p.dist(p) < near
        })
    }

    /// One surface that is this one as far as the other reaches too, and whether the normal of that agrees,
    /// where both are swept straight from the same curve and go on in each other.
    pub fn joined(&self, other: &FreeForm, near: f64) -> Option<(FreeForm, bool)> {
        let (Shape::Spline(one), Shape::Spline(two)) = (&self.shape, &other.shape) else { return None };
        one.joined(two, near).map(|(both, agree)| (both.into(), agree))
    }

    /// The plane, cylinder or cone it is a piece of, if it is one of those.
    pub fn plain(&self) -> Option<Surface> {
        let own = match &self.shape {
            Shape::Spline(s) => s,
            // Also where it is round its axis, as in Fusion.
            Shape::Helical(_) => return None,
        };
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
            let dense = 6 * (own.degree()[0].max(own.degree()[1]) + 1);
            let on = |cell: usize| {
                let (cu, cv) =
                    (self.spans.0[0][cell / self.spans.0[1].len()], self.spans.0[1][cell % self.spans.0[1].len()]);
                let place = |(a, b): (f64, f64), k: usize| a + (b - a) * k as f64 / dense as f64;
                (0..(dense + 1) * (dense + 1)).all(|k| {
                    let q = self.at(place(cu, k / (dense + 1)), place(cv, k % (dense + 1))).p;
                    s.dist(q).abs() < near
                })
            };
            (0..self.cells.len()).all(on).then_some(s)
        };
        let flat = own.points().iter().all(|q| (*q - p).dot(n).abs() < near);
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
    pub fn iso(&self, dir: usize, at: f64, from: f64, to: f64) -> Result<NurbsCurve> {
        match &self.shape {
            Shape::Spline(s) => Ok(s.iso(dir, at, from, to)),
            Shape::Helical(s) => s.iso(dir, at, from, to),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;
    use std::f64::consts::TAU;

    fn clamped(degree: usize, inner: &[f64]) -> Vec<f64> {
        [vec![0.0; degree + 1], inner.to_vec(), vec![1.0; degree + 1]].concat()
    }

    /// A wavy patch with weights, of different degrees and with knots in the middle.
    fn wavy() -> FreeForm {
        let wave = |i: usize, j: usize| {
            let (x, y) = (i as f64 * 0.8, j as f64 * 1.1);
            v3(x + 0.1 * y.sin(), y, 0.6 * (x * 1.3).sin() + 0.3 * (y * 0.9).cos())
        };
        let points = (0..30).map(|k| wave(k / 6, k % 6)).collect();
        let weights = (0..30).map(|k| 1.0 + 0.3 * f64::from(k * 7 % 5)).collect();
        Nurbs::new([2, 3], [clamped(2, &[0.3, 0.7]), clamped(3, &[0.4, 0.4])], points, weights).unwrap().into()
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
            let c = s.iso(dir, at, from, to).unwrap();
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
            FreeForm::from(Nurbs::over(&[a.clone(), b.clone()], 1, vec![0.0, 0.0, 1.0, 1.0]).unwrap()).moved(&tilt)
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
            let knots = [clamped(degree, &[]), clamped(degree, &[])];
            FreeForm::from(Nurbs::new([degree; 2], knots, points, vec![1.0; n * n]).unwrap())
        };
        assert_eq!(patch(1, (0.0, 1.0), 0.0).same(&patch(3, (0.3, 0.6), 0.0), 1e-9), Some(true));
        assert_eq!(patch(1, (0.0, 1.0), 0.0).same(&patch(3, (0.3, 0.6), 1e-5), 1e-6), None);
        // Side by side they have nothing in common.
        assert_eq!(patch(1, (0.0, 0.5), 0.0).same(&patch(1, (0.5, 1.0), 0.0), 1e-9), None);
    }
}
