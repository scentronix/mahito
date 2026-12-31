//! Solids from faces that are told by their surface and the edges round them, as other programs
//! describe a body.
//!
//! A curved face is cut into the same cells as one Mahito made itself: round its axis at the angles
//! the [`Registry`] has for it, and round the tube of a torus or from pole to pole of a sphere. Its
//! edges get a point wherever they cross from one cell into the next, so each cell can be filled by
//! itself: along the edges in it, and round its own border from where one leaves to where the next
//! comes in. That needs no seam, and it does not matter how far round a face goes.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, TAU};

use crate::arrange::{self, Region};
use crate::brep::{Brep, EdgeCurve};
use crate::build::{Dial, Registry};
use crate::math::{Frame, V2, V3, v2, v3};
use crate::nurbs::NurbsCurve;
use crate::solid::{Face, Facet, FxMap, KernelError, Label, Pool, Result, Sets, Solid, edge_key, edges_of};
use crate::surface::{Flat, Surface, flatten, settle};

/// What an edge runs along.
#[derive(Clone, Debug)]
pub enum Path {
    Line,
    /// Counter-clockwise about `frame.z`, from `frame.x`.
    Ellipse {
        frame: Frame,
        major: f64,
        minor: f64,
    },
    Spline(NurbsCurve),
}

#[derive(Clone, Debug)]
pub struct Rim {
    pub path: Path,
    /// The points it runs between, the same one twice when it is closed.
    pub ends: [u32; 2],
    /// Whether it runs the way its path does.
    pub along: bool,
}

#[derive(Clone, Debug)]
pub struct Patch {
    pub surface: Surface,
    /// Whether the solid is on the side the surface's normal points to.
    pub flip: bool,
    /// Edges with whether each is walked forwards, counter-clockwise seen from outside the solid.
    pub loops: Vec<Vec<(u32, bool)>>,
    /// Which of the shells of the body it is in: the outside, or a hollow.
    pub shell: u32,
}

/// The boundary of one body, in centimetres.
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub points: Vec<V3>,
    pub rims: Vec<Rim>,
    pub patches: Vec<Patch>,
}

/// How far from a line between cells a point still counts as on it. More than points that become one
/// are apart, so that a crossing right next to a corner can be left to the corner.
const NEAR: f64 = 1.5e-6;
/// How far an edge may be from the surfaces it is between, once it is moved to where they meet.
const TOUCH: f64 = 2e-6;
/// How far beside them it may have been before. The surfaces lead: many programs only write an edge as
/// near as their tolerance.
const LOOSE: f64 = 1e-3;
/// How far it may go to get there. Where surfaces nearly touch, a point beside them by little is far from
/// where they meet.
const MOVED: f64 = 5e-2;
/// How much an edge may turn from one point to the next, in the steps a circle takes. As often as it goes
/// from cell to cell is enough for one that runs aslant.
const BEND: f64 = 3.0;
/// The most cells of one face and points of one edge.
const MOST: usize = 1 << 20;

fn broken<T>(what: impl Into<String>) -> Result<T> {
    Err(KernelError::Broken(what.into()))
}

/// What is wrong by a distance, with how far that is and may be.
fn beside<T>(what: &str, by: f64, limit: f64) -> Result<T> {
    let mm = |cm: f64, more: usize| {
        let digits = (1.0 - (cm * 10.0).log10().floor()).clamp(0.0, 12.0) as usize + more;
        format!("{:.digits$} mm", cm * 10.0)
    };
    // As many digits as it takes to see that the one is more than the other.
    let more = (0..15).find(|more| mm(by, *more) != mm(limit, *more)).unwrap_or(0);
    broken(format!("{what}: by {}, and {} is the most.", mm(by, more), mm(limit, more)))
}

/// Whether a point is where its surfaces meet: how far beside them the file has it, how far beside them
/// it still is once it is moved to where they are nearest to each other, and how far it went.
fn check(said: f64, now: f64, moved: f64, what: &str) -> Result<()> {
    let apart = "Two faces do not meet where they have an edge or a corner";
    for (what, by, limit) in [(what, said, LOOSE), (apart, now, TOUCH), (what, moved, MOVED)] {
        // What is not a number is not near either.
        if by <= limit {
            continue;
        }
        return beside(what, by, limit);
    }
    Ok(())
}

/// The way from one angle to another that is less than half a turn.
fn turned(from: f64, to: f64) -> f64 {
    let d = to - from;
    d - (d / TAU).round() * TAU
}

// --- edges ---------------------------------------------------------------------------------------

/// The part of a path that an edge is, from 0 to 1.
enum Track<'a> {
    Line(V3, V3),
    Ellipse { frame: Frame, major: f64, minor: f64, start: f64, sweep: f64 },
    Spline { spline: &'a NurbsCurve, from: f64, to: f64 },
}

impl Track<'_> {
    fn at(&self, t: f64) -> V3 {
        match self {
            Track::Line(a, b) => a.lerp(*b, t),
            Track::Ellipse { frame, major, minor, start, sweep } => {
                let (sin, cos) = (start + sweep * t).sin_cos();
                frame.at(v2(major * cos, minor * sin))
            }
            Track::Spline { spline, from, to } => {
                let (low, high) = spline.range();
                let mut t = from + (to - from) * t;
                // One that is closed goes on where it began. Rounding alone is no reason to.
                let round = high - low;
                if t > high + 1e-9 * round {
                    t -= round;
                } else if t < low - 1e-9 * round {
                    t += round;
                }
                spline.at(t)
            }
        }
    }

    /// Where to look at it, so that nothing it does in between is missed.
    fn looks(&self, step: f64) -> Vec<f64> {
        let even = |n: usize| (0..=n).map(|i| i as f64 / n as f64).collect();
        match self {
            Track::Line(..) => even(1),
            Track::Ellipse { sweep, .. } => even((2.0 * sweep.abs() / step).ceil().max(4.0) as usize),
            Track::Spline { spline, from, to } => {
                let (low, high) = spline.range();
                let n = (2 * spline.degree).max(6);
                let mut all = vec![0.0, 1.0];
                all.extend((1..16).map(|i| f64::from(i) / 16.0));
                for (a, b) in spline.stretches() {
                    for t in (0..n).map(|i| a + (b - a) * i as f64 / n as f64) {
                        for t in [t, t + (high - low), t - (high - low)] {
                            let t = (t - from) / (to - from);
                            if t > 1e-9 && t < 1.0 - 1e-9 {
                                all.push(t);
                            }
                        }
                    }
                }
                all.sort_by(f64::total_cmp);
                all
            }
        }
    }
}

impl Rim {
    fn track(&self, a: V3, b: V3) -> Result<Track<'_>> {
        let closed = self.ends[0] == self.ends[1] || a.dist(b) < NEAR;
        let away = |p: V3, on: V3| {
            let by = p.dist(on);
            if by <= LOOSE { Ok(()) } else { beside("An edge does not go through the points it ends at", by, LOOSE) }
        };
        match &self.path {
            Path::Line => Ok(Track::Line(a, b)),
            Path::Ellipse { frame, major, minor } => {
                let angle = |p: V3| {
                    let q = frame.flat(p);
                    (q.y / minor).atan2(q.x / major)
                };
                let (start, end) = (angle(a), angle(b));
                let sweep = match (closed, self.along) {
                    (true, true) => TAU,
                    (true, false) => -TAU,
                    (false, true) => (end - start).rem_euclid(TAU),
                    (false, false) => -(start - end).rem_euclid(TAU),
                };
                let track = Track::Ellipse { frame: *frame, major: *major, minor: *minor, start, sweep };
                away(a, track.at(0.0))?;
                away(b, track.at(1.0))?;
                Ok(track)
            }
            Path::Spline(spline) => {
                let (low, high) = spline.range();
                let round = spline.at(low).dist(spline.at(high)) < NEAR;
                let (mut from, mut to) = (spline.nearest(a), spline.nearest(b));
                // Where it closes, either end of it is right.
                if round && (from == low || from == high) {
                    from = if self.along { low } else { high };
                }
                if round && (to == low || to == high) {
                    to = if self.along { high } else { low };
                }
                if closed {
                    to = if self.along { from + (high - low) } else { from - (high - low) };
                }
                if (to > from) != self.along {
                    if !round {
                        return broken("An edge runs against its curve.");
                    }
                    to += if self.along { high - low } else { low - high };
                }
                let track = Track::Spline { spline, from, to };
                away(a, track.at(0.0))?;
                away(b, track.at(1.0))?;
                Ok(track)
            }
        }
    }
}

/// Follows an edge between two faces and finds the points it needs.
struct Follow<'a> {
    track: Track<'a>,
    surfaces: [&'a Surface; 2],
    grids: Vec<&'a Grid>,
    step: f64,
    left: usize,
}

type Stop = (f64, V3);

impl Follow<'_> {
    fn at(&self, t: f64) -> V3 {
        settle(self.track.at(t), &self.surfaces)
    }

    /// The points of the edge between its ends.
    fn points(&mut self, a: V3, b: V3) -> Result<Vec<V3>> {
        let looks = self.track.looks(self.step);
        if looks.len() > MOST {
            return Err(KernelError::Unsupported("An edge of so many pieces".into()));
        }
        let mut found: Vec<Stop> = vec![(0.0, a)];
        let mut last = (0.0, a);
        for &t in &looks[1..] {
            let next = (t, if t == 1.0 { b } else { self.at(t) });
            // It is where the file says, give or take the digits that has, and it is on both surfaces.
            let off = |p: V3| self.surfaces.iter().map(|s| s.dist(p).abs()).fold(0.0, f64::max);
            let said = self.track.at(t);
            check(off(said), off(next.1), next.1.dist(said), "An edge is not on the two faces it is between")?;
            self.crossings(last, next, 0, &mut found)?;
            last = next;
        }
        let end = (1.0, b);
        let mut kept: Vec<Stop> = Vec::with_capacity(found.len() + 1);
        for stop in found {
            if kept.last().is_none_or(|p| p.1.dist(stop.1) > NEAR) && (stop.0 == 0.0 || stop.1.dist(b) > NEAR) {
                kept.push(stop);
            }
        }
        // What is flat between an edge and a line has no area without a point on the curve.
        if kept.len() == 1 && !matches!(self.track, Track::Line(..)) && a.dist(b) > 4.0 * NEAR {
            kept.push((0.5, self.at(0.5)));
        }
        kept.push(end);
        let mut out = Vec::new();
        for w in kept.windows(2) {
            if w[0].0 > 0.0 {
                out.push(w[0].1);
            }
            self.fill(w[0], w[1], 0, &mut out)?;
        }
        Ok(out)
    }

    /// Where it goes from one cell into another between two points close together.
    fn crossings(&mut self, a: Stop, b: Stop, deep: usize, out: &mut Vec<Stop>) -> Result<()> {
        self.left = self.left.checked_sub(1).ok_or_else(|| KernelError::Unsupported("An edge as long".into()))?;
        let mut found: Vec<Stop> = Vec::new();
        for grid in &self.grids {
            let (mut p, mut q) = (grid.uv(a.1), grid.uv(b.1));
            // A pole is at every angle.
            match (grid.at_pole(a.1), grid.at_pole(b.1)) {
                (true, _) => p.0 = q.0,
                (_, true) => q.0 = p.0,
                _ => {}
            }
            for (lines, from, to, round) in [(&grid.us, p.0, q.0, true), (&grid.vs, p.1, q.1, grid.tube())] {
                let way = if round { turned(from, to) } else { to - from };
                if round && way.abs() > 2.0 && grid.near_pole(a.1, b.1) {
                    // It passes the pole, where the angle about the axis turns over at once.
                    let t = 0.5 * (a.0 + b.0);
                    let middle = (t, self.at(t));
                    if deep > 45 || grid.at_pole(middle.1) {
                        out.push((t, grid.pole(middle.1)));
                        return Ok(());
                    }
                    self.crossings(a, middle, deep + 1, out)?;
                    return self.crossings(middle, b, deep + 1, out);
                }
                for &line in lines {
                    let to = if round { turned(from, line) } else { line - from };
                    let between = if way > 0.0 { to > 0.0 && to <= way } else { to <= 0.0 && to > way };
                    if !between {
                        continue;
                    }
                    let off = |p: V3| {
                        let (u, v) = grid.uv(p);
                        if std::ptr::eq(lines, &grid.us) {
                            turned(line, u)
                        } else if round {
                            turned(line, v)
                        } else {
                            v - line
                        }
                    };
                    // Along the line there is nothing to cross.
                    let wide = if std::ptr::eq(lines, &grid.us) { grid.reach(a.1) } else { grid.wide() };
                    if off(a.1).abs().max(off(b.1).abs()) * wide < NEAR {
                        continue;
                    }
                    found.push(self.root(a, b, off));
                }
            }
        }
        found.sort_by(|p, q| p.0.total_cmp(&q.0));
        out.extend(found);
        Ok(())
    }

    fn root(&self, mut a: Stop, mut b: Stop, off: impl Fn(V3) -> f64) -> Stop {
        let (mut x, mut y) = (off(a.1), off(b.1));
        if x == 0.0 {
            return a;
        }
        for i in 0..80 {
            if y == 0.0 || b.0 - a.0 < 1e-15 {
                break;
            }
            // By the line between them, and now and then the middle for one that is far from straight.
            let part = if i % 3 == 2 { 0.5 } else { (x / (x - y)).clamp(0.0, 1.0) };
            let t = a.0 + (b.0 - a.0) * part;
            let middle = (t, self.at(t));
            let z = off(middle.1);
            if z.abs() < 1e-14 {
                return middle;
            }
            if (z > 0.0) == (x > 0.0) {
                (a, x) = (middle, z);
            } else {
                (b, y) = (middle, z);
            }
        }
        if x.abs() < y.abs() { a } else { b }
    }

    /// More points between two, where it bends more than a facet may or leaves the cells they are in.
    fn fill(&mut self, a: Stop, b: Stop, deep: usize, out: &mut Vec<V3>) -> Result<()> {
        if matches!(self.track, Track::Line(..)) {
            return Ok(());
        }
        let t = 0.5 * (a.0 + b.0);
        let middle = (t, self.at(t));
        let chord = a.1.dist(b.1);
        let beside = middle.1.dist(a.1.lerp(b.1, 0.5));
        let bends = beside > 2.0 * NEAR && 8.0 * beside > BEND * self.step * chord;
        let apart = self.grids.iter().any(|g| g.parted(a.1, b.1, middle.1));
        if !(bends || apart) || (a.1.dist(middle.1) < NEAR && middle.1.dist(b.1) < NEAR) {
            return Ok(());
        }
        if deep > 40 {
            return broken("An edge could not be followed.");
        }
        self.left = self.left.checked_sub(1).ok_or_else(|| KernelError::Unsupported("An edge as long".into()))?;
        self.fill(a, middle, deep + 1, out)?;
        if middle.1.dist(a.1) > NEAR && middle.1.dist(b.1) > NEAR {
            out.push(middle.1);
        }
        self.fill(middle, b, deep + 1, out)
    }
}

// --- the cells of a curved face ------------------------------------------------------------------

/// The lines that cut a curved surface into cells: `us` at angles about its axis, `vs` across it. Cell
/// `k` is between line `k - 1` and line `k`.
#[derive(Clone, Debug)]
struct Grid {
    surface: Surface,
    /// At the middle of the surface, or the tip of a cone, with angles counted as the registry does.
    frame: Frame,
    us: Vec<f64>,
    vs: Vec<f64>,
}

/// Where a point is among lines: on one of them, or in a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Among {
    On(usize),
    In(usize),
}

use Among::{In, On};

#[derive(Clone, Copy, Debug)]
struct Spot {
    u: f64,
    v: f64,
    i: Among,
    j: Among,
    pole: bool,
}

/// How far along the border of a cell: its side, counter-clockwise from the bottom, and how far along
/// that. A corner is where the next side begins.
type Along = (u8, f64);

type Cell = (usize, usize);

impl Grid {
    /// Without its lines.
    fn of(surface: &Surface, about: V3) -> Option<Grid> {
        let (o, axis) = match surface {
            Surface::Plane { .. } => return None,
            Surface::Sphere { o, .. } => (*o, about),
            _ => surface.axis()?,
        };
        Some(Grid {
            surface: surface.clone(),
            frame: Frame { o, ..Registry::frame(o, axis) },
            us: Vec::new(),
            vs: Vec::new(),
        })
    }

    /// What its lines are divided round: the axis, and the tube or the way from pole to pole.
    fn dials(&self) -> (Dial, Option<Dial>) {
        let line = Registry::frame(self.frame.o, self.frame.z);
        let height = (self.frame.o - line.o).dot(line.z);
        let tube = match self.surface {
            Surface::Torus { major, minor, .. } => Some(Dial::tube(&line, v2(major, height), minor)),
            Surface::Sphere { r, .. } => Some(Dial::tube(&line, v2(0.0, height), r)),
            _ => None,
        };
        (Dial::about(self.frame.o, self.frame.z), tube)
    }

    fn draw(&mut self, registry: &mut Registry) -> Result<()> {
        let (about, tube) = self.dials();
        self.us = registry.round(&about);
        self.vs = tube.map(|dial| registry.round(&dial)).unwrap_or_default();
        match self.surface {
            Surface::Cone { .. } => self.vs = vec![0.0],
            Surface::Sphere { .. } => {
                let mut vs: Vec<f64> = self.vs.iter().map(|v| turned(0.0, *v)).collect();
                vs.retain(|v| v.abs() < FRAC_PI_2 - 1e-6);
                vs.extend([-FRAC_PI_2, FRAC_PI_2]);
                vs.sort_by(f64::total_cmp);
                self.vs = vs;
            }
            _ => {}
        }
        if self.us.len().saturating_mul(self.vs.len()) > MOST {
            return Err(KernelError::Unsupported("A round face with so many edges".into()));
        }
        Ok(())
    }

    /// Whether `v` goes round too.
    fn tube(&self) -> bool {
        matches!(self.surface, Surface::Torus { .. })
    }

    fn uv(&self, p: V3) -> (f64, f64) {
        let q = self.frame.local(p);
        let out = q.x.hypot(q.y);
        let v = match self.surface {
            Surface::Sphere { .. } => q.z.atan2(out),
            Surface::Torus { major, .. } => q.z.atan2(out - major).rem_euclid(TAU),
            _ => q.z,
        };
        (q.y.atan2(q.x).rem_euclid(TAU), v)
    }

    fn at(&self, u: f64, v: f64) -> V3 {
        let (r, z) = match self.surface {
            Surface::Cylinder { r, .. } => (r, v),
            Surface::Cone { half, .. } => (v.abs() * half.tan(), v),
            Surface::Sphere { r, .. } => (r * v.cos(), r * v.sin()),
            Surface::Torus { major, minor, .. } => (major + minor * v.cos(), minor * v.sin()),
            Surface::Plane { .. } | Surface::Free(_) => (0.0, 0.0),
        };
        self.frame.point(v3(r * u.cos(), r * u.sin(), z))
    }

    /// How far it is across for each unit of `v`.
    fn wide(&self) -> f64 {
        match self.surface {
            Surface::Sphere { r, .. } => r,
            Surface::Torus { minor, .. } => minor,
            _ => 1.0,
        }
    }

    /// How far it is round the axis for each radian.
    fn reach(&self, p: V3) -> f64 {
        let q = self.frame.local(p);
        q.x.hypot(q.y)
    }

    /// Whether line `j` is one point: the tip of a cone, or an end of a sphere's axis.
    fn is_pole(&self, j: usize) -> bool {
        match self.surface {
            Surface::Cone { .. } => true,
            Surface::Sphere { .. } => j == 0 || j + 1 == self.vs.len(),
            _ => false,
        }
    }

    fn has_poles(&self) -> bool {
        matches!(self.surface, Surface::Cone { .. } | Surface::Sphere { .. })
    }

    fn at_pole(&self, p: V3) -> bool {
        self.has_poles() && self.reach(p) < NEAR
    }

    fn near_pole(&self, a: V3, b: V3) -> bool {
        self.has_poles() && self.reach(a).min(self.reach(b)) <= a.dist(b)
    }

    fn pole(&self, near: V3) -> V3 {
        match self.surface {
            Surface::Sphere { r, .. } => {
                self.frame.o + self.frame.z * r.copysign((near - self.frame.o).dot(self.frame.z))
            }
            _ => self.frame.o,
        }
    }

    fn among(lines: &[f64], x: f64, round: bool, near: f64) -> Among {
        let n = lines.len();
        let next = lines.partition_point(|line| *line <= x);
        let off = |k: usize| if round { turned(lines[k], x) } else { x - lines[k] };
        let beside = match (n, round) {
            (0, _) => return In(0),
            (_, true) => [Some((next + n - 1) % n), Some(next % n)],
            _ => [next.checked_sub(1), (next < n).then_some(next)],
        };
        let nearest = beside.into_iter().flatten().min_by(|&a, &b| off(a).abs().total_cmp(&off(b).abs()));
        match nearest {
            Some(k) if off(k).abs() < near => On(k),
            _ => In(if round { next % n } else { next }),
        }
    }

    fn spot(&self, p: V3) -> Spot {
        let (u, v) = self.uv(p);
        let pole = self.at_pole(p);
        let mut j = Self::among(&self.vs, v, self.tube(), NEAR / self.wide());
        if pole && self.vs.len() > 1 {
            j = On(if v > 0.0 { self.vs.len() - 1 } else { 0 });
        } else if pole {
            j = On(0);
        } else if let On(k) = j
            && self.is_pole(k)
        {
            // Beside the pole, not on it.
            j = In(if v > self.vs[k] || (k == 0 && self.vs.len() > 1) { k + 1 } else { k });
        }
        let i = Self::among(&self.us, u, true, NEAR / self.reach(p).max(NEAR));
        // What is on a line is there exactly, so that all that is on it compares as it should.
        let u = if let On(k) = i { self.us[k] } else { u };
        let v = if let On(k) = j { self.vs[k] } else { v };
        Spot { u, v, i, j, pole }
    }

    /// The cells on both sides of a line, or the one that a point is in.
    fn beside(at: Among, count: usize, round: bool) -> [usize; 2] {
        match at {
            In(k) => [k, k],
            On(k) if round => [k, (k + 1) % count],
            On(k) => [k, k + 1],
        }
    }

    /// The cell that the edge from `p` to `q` is in. One along a line is in the cell on its left.
    fn cell(&self, p: &Spot, q: &Spot) -> Option<Cell> {
        let share = |a: [usize; 2], b: [usize; 2]| {
            let mut both: Vec<usize> = a.into_iter().filter(|k| b.contains(k)).collect();
            both.dedup();
            both
        };
        let (n, m) = (self.us.len(), self.vs.len());
        let i = match (p.pole, q.pole) {
            (true, true) => return None,
            (true, _) => share(Self::beside(q.i, n, true), Self::beside(q.i, n, true)),
            (_, true) => share(Self::beside(p.i, n, true), Self::beside(p.i, n, true)),
            _ => share(Self::beside(p.i, n, true), Self::beside(q.i, n, true)),
        };
        let j = share(Self::beside(p.j, m, self.tube()), Self::beside(q.j, m, self.tube()));
        let up = if self.tube() { turned(p.v, q.v) } else { q.v - p.v };
        let i = match i[..] {
            [i] => i,
            // On the line: upwards the cell below it in angle is on the left.
            [below, above] if up != 0.0 => {
                if up > 0.0 {
                    below
                } else {
                    above
                }
            }
            _ => return None,
        };
        let right = turned(p.u, q.u);
        let j = match j[..] {
            [j] => j,
            [below, above] if right != 0.0 && !p.pole && !q.pole => {
                if right > 0.0 {
                    above
                } else {
                    below
                }
            }
            _ => return None,
        };
        Some((i, j))
    }

    /// Whether an edge has to have a point between two: they are not in one cell, or both on a line
    /// that `middle` is not on.
    fn parted(&self, a: V3, b: V3, middle: V3) -> bool {
        let [a, b, m] = [a, b, middle].map(|p| self.spot(p));
        let bulges = |x: Among, y: Among, z: Among| matches!(x, On(_)) && x == y && x != z;
        self.cell(&a, &b).is_none()
            || (bulges(a.i, b.i, m.i) && ![a, b, m].iter().any(|s| s.pole))
            || (bulges(a.j, b.j, m.j) && !a.pole)
    }

    // The lines round a cell: left and right, bottom and top.
    fn walls(&self, i: usize) -> [usize; 2] {
        [(i + self.us.len() - 1) % self.us.len(), i]
    }

    fn floors(&self, j: usize) -> [Option<usize>; 2] {
        let m = self.vs.len();
        if self.tube() { [Some((j + m - 1) % m), Some(j)] } else { [j.checked_sub(1), (j < m).then_some(j)] }
    }

    /// How far a point is into a cell, to the right and up.
    fn into(&self, (i, j): Cell, spot: &Spot) -> V2 {
        let [left, right] = self.walls(i);
        let [low, _] = self.floors(j);
        let wide = (self.us[right] - self.us[left]).rem_euclid(TAU);
        let x = match spot.i {
            On(k) if k == left => 0.0,
            On(k) if k == right => wide,
            _ => (spot.u - self.us[left]).rem_euclid(TAU),
        };
        let y = match (spot.j, low) {
            (On(k), Some(low)) if self.tube() && k == low => 0.0,
            (_, Some(low)) if self.tube() => (spot.v - self.vs[low]).rem_euclid(TAU),
            _ => spot.v,
        };
        v2(x, y)
    }

    /// Where a point on the border of a cell is along it. At a pole that is told by the angle the edge
    /// there comes in at, which `beside` has.
    fn along(&self, cell: Cell, spot: &Spot, beside: &Spot) -> Option<Along> {
        let ([left, right], [low, high]) = (self.walls(cell.0), self.floors(cell.1));
        let spot = if spot.pole { Spot { u: beside.u, i: beside.i, ..*spot } } else { *spot };
        let at = self.into(cell, &spot);
        let is = |at: Among, line: Option<usize>| line.is_some_and(|line| at == On(line));
        let (l, r) = (is(spot.i, Some(left)), is(spot.i, Some(right)));
        let (b, t) = (is(spot.j, low), is(spot.j, high));
        Some(match (l, r, b, t) {
            (_, false, true, _) => (0, at.x),
            (_, true, _, false) => (1, at.y),
            (false, _, _, true) => (2, -at.x),
            (true, ..) => (3, -at.y),
            _ => return None,
        })
    }
}

/// Fills one curved face, whose loops have it on their left seen from outside its surface.
struct Fill<'a> {
    grid: &'a Grid,
    pool: &'a mut Pool,
    spots: FxMap<u32, Spot>,
    /// The points on each stretch of line between two others, as cells see them: upwards along the
    /// lines about the axis, and to the right along those across it.
    walls: FxMap<(u32, u32), Vec<(f64, u32)>>,
    floors: FxMap<(u32, u32), Vec<(f64, u32)>>,
    corners: FxMap<(u32, u32), u32>,
    out: Vec<Facet>,
    face: u32,
}

/// The edges in one cell: those that come in and go out over its border, and those that go round.
#[derive(Default)]
struct Inside {
    chains: Vec<(Along, Vec<u32>, Along)>,
    rings: Vec<Vec<u32>>,
}

const NONE: u32 = u32::MAX;

impl Fill<'_> {
    fn key(a: usize, b: usize) -> (u32, u32) {
        (a as u32, b as u32)
    }

    fn run(&mut self, loops: &[Vec<u32>]) -> Result<()> {
        for &p in loops.iter().flatten() {
            if self.spots.contains_key(&p) {
                continue;
            }
            let spot = self.grid.spot(self.pool.points[p as usize]);
            self.spots.insert(p, spot);
            let cell = |at: Among| if let In(k) = at { k } else { 0 };
            let into = self.grid.into((cell(spot.i), cell(spot.j)), &spot);
            match (spot.i, spot.j) {
                (_, On(j)) if spot.pole => {
                    self.corners.insert(Self::key(0, j), p);
                }
                (On(i), On(j)) => {
                    self.corners.insert(Self::key(i, j), p);
                }
                (On(i), In(j)) => self.walls.entry(Self::key(i, j)).or_default().push((into.y, p)),
                (In(i), On(j)) => self.floors.entry(Self::key(j, i)).or_default().push((into.x, p)),
                _ => {}
            }
        }
        let mut cells: BTreeMap<Cell, Inside> = BTreeMap::new();
        for ring in loops {
            self.part(ring, &mut cells)?;
        }
        let mut queue: Vec<Cell> = Vec::new();
        if loops.is_empty() {
            match self.grid.surface {
                Surface::Sphere { .. } => queue.push((0, 1)),
                Surface::Torus { major, minor, .. } if major > minor + NEAR => queue.push((0, 0)),
                _ => return broken("A face has no edges to end at."),
            }
        }
        for (cell, inside) in &cells {
            self.cell(*cell, inside, &mut queue)?;
        }
        // What an edge does not reach is whole or not there at all: whole beside what is.
        let mut done: std::collections::BTreeSet<Cell> = cells.into_keys().collect();
        while let Some(cell) = queue.pop() {
            if done.insert(cell) {
                self.cell(cell, &Inside::default(), &mut queue)?;
            }
        }
        Ok(())
    }

    /// Parts a loop where it goes from one cell to another.
    fn part(&mut self, ring: &[u32], cells: &mut BTreeMap<Cell, Inside>) -> Result<()> {
        let n = ring.len();
        let spot = |i: usize| self.spots[&ring[i % n]];
        let mut own = Vec::with_capacity(n);
        for i in 0..n {
            let Some(cell) = self.grid.cell(&spot(i), &spot(i + 1)) else {
                return broken("The edges of a round face could not be followed.");
            };
            own.push(cell);
        }
        let begins = |i: usize| own[i % n] != own[(i + n - 1) % n] || spot(i).pole;
        let Some(first) = (0..n).find(|i| begins(*i)) else {
            cells.entry(own[0]).or_default().rings.push(ring.to_vec());
            return Ok(());
        };
        let mut i = first;
        while i < first + n {
            let end = (i + 1..=first + n).find(|k| begins(*k)).unwrap_or(first + n);
            let cell = own[i % n];
            let ends =
                [self.grid.along(cell, &spot(i), &spot(i + 1)), self.grid.along(cell, &spot(end), &spot(end - 1))];
            let [Some(from), Some(to)] = ends else {
                return broken("The edges of a round face could not be followed.");
            };
            let mut chain: Vec<u32> = (i..=end).map(|k| ring[k % n]).collect();
            let inside = cells.entry(cell).or_default();
            if chain[0] == chain[chain.len() - 1] && !spot(i).pole {
                // It only touches the border.
                chain.pop();
                inside.rings.push(chain);
            } else {
                inside.chains.push((from, chain, to));
            }
            i = end;
        }
        Ok(())
    }

    fn corner(&mut self, wall: usize, floor: usize) -> u32 {
        let key = Self::key(if self.grid.is_pole(floor) { 0 } else { wall }, floor);
        if let Some(p) = self.corners.get(&key) {
            return *p;
        }
        let p = self.pool.add(self.grid.at(self.grid.us[wall], self.grid.vs[floor]));
        self.corners.insert(key, p);
        p
    }

    /// The points on the border of a cell, in their order. Where it does not end there is none.
    fn border(&mut self, cell: Cell) -> Vec<(Along, u32)> {
        let ([left, right], [low, high]) = (self.grid.walls(cell.0), self.grid.floors(cell.1));
        let wide = (self.grid.us[right] - self.grid.us[left]).rem_euclid(TAU);
        let mut out = Vec::new();
        let floor = |f: usize| Self::key(f, cell.0);
        match low {
            Some(low) => {
                let bottom = if self.grid.tube() { 0.0 } else { self.grid.vs[low] };
                out.push(((0, 0.0), self.corner(left, low)));
                out.push(((1, bottom), self.corner(right, low)));
                out.extend(self.floors.get(&floor(low)).into_iter().flatten().map(|(x, p)| ((0, *x), *p)));
            }
            None => out.push(((0, 0.0), NONE)),
        }
        match high {
            Some(high) => {
                let top = match low {
                    Some(low) if self.grid.tube() => (self.grid.vs[high] - self.grid.vs[low]).rem_euclid(TAU),
                    _ => self.grid.vs[high],
                };
                out.push(((2, -wide), self.corner(right, high)));
                out.push(((3, -top), self.corner(left, high)));
                out.extend(self.floors.get(&floor(high)).into_iter().flatten().map(|(x, p)| ((2, -*x), *p)));
            }
            None => out.push(((2, -wide), NONE)),
        }
        for (side, wall, sign) in [(1, right, 1.0), (3, left, -1.0)] {
            let points = self.walls.get(&Self::key(wall, cell.1)).into_iter().flatten();
            out.extend(points.map(|(y, p)| ((side, sign * y), *p)));
        }
        out.sort_by(|a, b| order(a.0, b.0));
        out
    }

    /// Fills what is on the left of the edges in a cell, or all of it.
    fn cell(&mut self, cell: Cell, inside: &Inside, queue: &mut Vec<Cell>) -> Result<()> {
        let border = self.border(cell);
        let grid = self.grid;
        let (n, m) = (grid.us.len(), grid.vs.len());
        let mut beside = |from: Along, to: Along| {
            let [low, high] = grid.floors(cell.1);
            if from.0 == to.0 && from.1 == to.1 {
                return;
            }
            let next = match from.0 {
                0 if low.is_some_and(|k| !grid.is_pole(k)) => (cell.0, (cell.1 + m - 1) % m),
                1 => ((cell.0 + 1) % n, cell.1),
                2 if high.is_some_and(|k| !grid.is_pole(k)) => {
                    (cell.0, if grid.tube() { (cell.1 + 1) % m } else { cell.1 + 1 })
                }
                3 => ((cell.0 + n - 1) % n, cell.1),
                _ => return,
            };
            queue.push(next);
        };
        // Along the border from one place to another, counter-clockwise.
        let mut walk = |from: Along, to: Along, out: &mut Vec<u32>| {
            let after = |p: Along| order(p, from).is_gt();
            let before = |p: Along| order(p, to).is_lt();
            let on: Vec<&(Along, u32)> = if order(from, to).is_le() {
                border.iter().filter(|(p, _)| after(*p) && before(*p)).collect()
            } else {
                border.iter().filter(|(p, _)| after(*p)).chain(border.iter().filter(|(p, _)| before(*p))).collect()
            };
            let mut last = from;
            for (at, p) in on {
                if *p == NONE {
                    return broken("A round face does not end anywhere.");
                }
                beside(last, *at);
                out.push(*p);
                last = *at;
            }
            beside(last, to);
            Ok(())
        };
        let mut outers: Vec<Vec<u32>> = Vec::new();
        let mut left: Vec<usize> = (0..inside.chains.len()).collect();
        while let Some(first) = left.pop() {
            let mut out = Vec::new();
            let mut at = first;
            loop {
                let (_, chain, end) = &inside.chains[at];
                out.extend(chain);
                let ahead = |k: usize| {
                    let start = inside.chains[k].0;
                    (order(start, *end).is_lt(), start)
                };
                let next = left
                    .iter()
                    .copied()
                    .chain([first])
                    .min_by(|a, b| {
                        let (a, b) = (ahead(*a), ahead(*b));
                        a.0.cmp(&b.0).then(order(a.1, b.1))
                    })
                    .unwrap_or(first);
                walk(*end, inside.chains[next].0, &mut out)?;
                if next == first {
                    break;
                }
                left.retain(|k| *k != next);
                at = next;
            }
            outers.push(out);
        }
        let mut holes: Vec<Vec<u32>> = Vec::new();
        for ring in &inside.rings {
            let place = |p: &u32| grid.into(cell, &self.spots[p]);
            let area = arrange::signed_area(ring.iter().map(place).collect::<Vec<_>>().into_iter());
            if area > 0.0 { outers.push(ring.clone()) } else { holes.push(ring.clone()) }
        }
        if outers.is_empty() {
            let mut out = Vec::new();
            // All the way round, from the first corner.
            if let Some((start, p)) = border.first().copied().filter(|(_, p)| *p != NONE) {
                out.push(p);
                walk(start, (4, 0.0), &mut out)?;
            } else {
                return broken("A round face does not end anywhere.");
            }
            outers.push(out);
        }
        self.emit(outers, holes)
    }

    fn emit(&mut self, outers: Vec<Vec<u32>>, holes: Vec<Vec<u32>>) -> Result<()> {
        let tidy = |mut ring: Vec<u32>| {
            ring.dedup();
            while ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            ring
        };
        let mut regions: Vec<(Vec<u32>, Vec<Vec<u32>>)> =
            outers.into_iter().map(tidy).filter(|r| r.len() > 2).map(|r| (r, Vec::new())).collect();
        if regions.is_empty() {
            return Ok(());
        }
        let at = |p: u32| self.pool.points[p as usize];
        // Seen from straight above its middle, a cell is nearly flat.
        let ring = &regions[0].0;
        let middle = ring.iter().fold(V3::ZERO, |s, p| s + at(*p)) * (1.0 / ring.len() as f64);
        let above = self.grid.surface.normal(middle);
        let axes = Flat::through(middle, above).axes();
        let flat = |ring: &[u32]| ring.iter().map(|p| flatten(axes, at(*p))).collect::<Vec<V2>>();
        for hole in holes.into_iter().map(tidy) {
            let p = flat(&hole)[0];
            let several = regions.len() > 1;
            let owner =
                regions.iter_mut().find(|(r, _)| !several || arrange::inside(p, [flat(r).as_slice()].into_iter()));
            match owner {
                Some((_, own)) => own.push(hole),
                None => return broken("A hole in a round face is not in it."),
            }
        }
        for (outer, holes) in regions {
            let mut loops = vec![outer];
            loops.extend(holes);
            let mut n = V3::ZERO;
            for (a, b) in edges_of(&loops[..1]) {
                n += (at(a) - middle).cross(at(b) - middle);
            }
            let whole = Flat::through(at(loops[0][0]), n);
            if n.dot(above) > 0.0 && loops.iter().flatten().all(|p| whole.dist(at(*p)).abs() < 1e-9) {
                self.out.push(Facet::new(whole, loops, self.face));
                continue;
            }
            for t in triangles(&loops, |p| flatten(axes, at(p))) {
                let [a, b, c] = t.map(at);
                let n = (b - a).cross(c - a);
                let flat = Flat::through(a, if n.len() > 1e-14 { n } else { above });
                self.out.push(Facet::new(flat, vec![t.to_vec()], self.face));
            }
        }
        Ok(())
    }
}

fn order(a: Along, b: Along) -> std::cmp::Ordering {
    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
}

/// Cuts loops into triangles, none of which has its corners in one line: those would stand upright on
/// the curve that is a line here.
fn triangles(loops: &[Vec<u32>], place: impl Fn(u32) -> V2) -> Vec<[u32; 3]> {
    let numbers: Vec<u32> = loops.iter().flatten().copied().collect();
    let points: Vec<V2> = numbers.iter().map(|p| place(*p)).collect();
    let mut count = 0;
    let mut rings = loops.iter().map(|ring| {
        let ring: Vec<u32> = (count..count + ring.len() as u32).collect();
        count += ring.len() as u32;
        ring
    });
    let region = Region { outer: rings.next().unwrap_or_default(), holes: rings.collect() };
    // A point that is in the loops twice goes by its first place.
    let mut firsts: FxMap<u32, u32> = FxMap::default();
    let first: Vec<u32> = numbers.iter().enumerate().map(|(i, n)| *firsts.entry(*n).or_insert(i as u32)).collect();
    let mut all: Vec<[u32; 3]> = arrange::triangulate(&points, &region)
        .into_iter()
        .map(|t| t.map(|i| first[i as usize]))
        .filter(|[a, b, c]| a != b && b != c && c != a)
        .collect();
    // The corner that lies on the side across from it, if one does.
    let level = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let sides = [b.dist(c), c.dist(a), a.dist(b)];
        let k = (0..3).max_by(|&i, &j| sides[i].total_cmp(&sides[j]))?;
        ((b - a).cross(c - a).abs() < 1e-7 * sides[k] * sides[k]).then_some(k)
    };
    for _ in 0..4 * all.len() {
        let found = all.iter().enumerate().find_map(|(i, t)| {
            let k = level(t)?;
            let (m, p, q) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            // The triangle on the other side takes the point up into that side.
            let (j, x) = all
                .iter()
                .enumerate()
                .find_map(|(j, o)| (0..3).find(|&e| o[e] == q && o[(e + 1) % 3] == p).map(|e| (j, o[(e + 2) % 3])))?;
            (x != m).then_some((i, j, [m, p, x], [q, m, x]))
        });
        let Some((i, j, one, two)) = found else { break };
        (all[i], all[j]) = (one, two);
    }
    all.into_iter().map(|t| t.map(|i| numbers[i as usize])).collect()
}

// --- bodies --------------------------------------------------------------------------------------

/// Patches that are one face.
struct Joined {
    surface: Surface,
    flip: bool,
    shell: u32,
    loops: Vec<Vec<(u32, bool)>>,
}

impl Outline {
    pub fn moved(&self, by: &Frame) -> Outline {
        let mirrored = by.is_mirrored();
        // An ellipse is told by the x and y of its frame, so one seen in a mirror is still right.
        let path = |path: &Path| match path {
            Path::Line => Path::Line,
            Path::Ellipse { frame, major, minor } => {
                Path::Ellipse { frame: by.then(frame), major: *major, minor: *minor }
            }
            Path::Spline(spline) => Path::Spline(spline.moved(by)),
        };
        let turn = |ring: &Vec<(u32, bool)>| {
            if mirrored { ring.iter().rev().map(|(e, way)| (*e, !way)).collect() } else { ring.clone() }
        };
        Outline {
            points: self.points.iter().map(|p| by.point(*p)).collect(),
            rims: self.rims.iter().map(|r| Rim { path: path(&r.path), ..r.clone() }).collect(),
            patches: self
                .patches
                .iter()
                .map(|p| Patch { surface: p.surface.moved(by), loops: p.loops.iter().map(turn).collect(), ..*p })
                .collect(),
        }
    }

    /// The faces, with the halves of round ones joined as Fusion does when it reads a file: a cylinder
    /// in two halves is one face there. Two parts of one plane stay two.
    fn joined(&self) -> Result<Vec<Joined>> {
        let mut uses: Vec<Vec<(u32, bool)>> = vec![Vec::new(); self.rims.len()];
        for (p, patch) in self.patches.iter().enumerate() {
            for &(e, way) in patch.loops.iter().flatten() {
                uses[e as usize].push((p as u32, way));
            }
        }
        let used = uses.iter().filter(|u| !u.is_empty());
        let open = used.clone().filter(|u| u.len() == 1).count();
        if open > 0 {
            return broken(format!("Its faces do not close: {open} edges have a face on one side only."));
        }
        if used.clone().any(|u| u.len() > 2) {
            return Err(KernelError::Impossible(
                "It touches itself along an edge, which leaves no thickness there.".into(),
            ));
        }
        if used.clone().any(|u| u[0].1 == u[1].1) {
            return broken("Two of its faces do not agree on which side is the outside.");
        }
        let mut sets = Sets::new(self.patches.len());
        for (rim, uses) in self.rims.iter().zip(&uses) {
            if let [(a, _), (b, _)] = uses[..] {
                let [p, q] = [a, b].map(|i| &self.patches[i as usize]);
                // A curve between two parts of one plane is told by neither of them.
                let plane = p.surface.is_plane() && matches!(rim.path, Path::Line);
                if a != b && !plane && p.flip == q.flip && p.surface.same(&q.surface).is_some() {
                    sets.join(a, b);
                }
            }
        }
        // What comes after each edge as a face walks it. Where the face is on both sides, the walk goes
        // on after the other side instead, and neither is left.
        let walks: Vec<(u32, bool, u32)> = {
            let mut out = Vec::new();
            for (p, patch) in self.patches.iter().enumerate() {
                out.extend(patch.loops.iter().flatten().map(|(e, way)| (*e, *way, p as u32)));
            }
            out
        };
        let mut next = vec![0usize; walks.len()];
        let mut start = 0;
        for ring in self.patches.iter().flat_map(|p| &p.loops) {
            for i in 0..ring.len() {
                next[start + i] = start + (i + 1) % ring.len();
            }
            start += ring.len();
        }
        let mut sides: FxMap<(u32, u32), usize> = FxMap::default();
        for (i, (e, way, _)) in walks.iter().enumerate() {
            sides.insert((*e, u32::from(*way)), i);
        }
        let twin = |i: usize| sides[&(walks[i].0, u32::from(!walks[i].1))];
        let gone: Vec<bool> = (0..walks.len()).map(|i| sets.find(walks[i].2) == sets.find(walks[twin(i)].2)).collect();
        let mut places: FxMap<u32, usize> = FxMap::default();
        let mut out: Vec<Joined> = Vec::new();
        for (p, patch) in self.patches.iter().enumerate() {
            places.entry(sets.find(p as u32)).or_insert_with(|| {
                out.push(Joined {
                    surface: patch.surface.clone(),
                    flip: patch.flip,
                    shell: patch.shell,
                    loops: Vec::new(),
                });
                out.len() - 1
            });
        }
        let mut seen = gone.clone();
        for first in 0..walks.len() {
            let mut ring = Vec::new();
            let mut at = first;
            while !seen[at] {
                seen[at] = true;
                ring.push((walks[at].0, walks[at].1));
                at = next[at];
                let mut hops = 0;
                while gone[at] && hops <= walks.len() {
                    at = next[twin(at)];
                    hops += 1;
                }
            }
            if !ring.is_empty() {
                out[places[&sets.find(walks[first].2)]].loops.push(ring);
            }
        }
        Ok(out)
    }

    /// Finds where its faces are divided, which the lines they are about learn first.
    pub fn plan(&self, registry: &mut Registry) -> Result<Plan<'_>> {
        let faces = self.joined()?;
        if faces.iter().any(|face| face.surface.free().is_some()) {
            return Err(KernelError::Unsupported("A free-form face told by its edges".into()));
        }
        let mut sides: Vec<Vec<u32>> = vec![Vec::new(); self.rims.len()];
        let mut at: Vec<Vec<&Surface>> = vec![Vec::new(); self.points.len()];
        for (f, face) in faces.iter().enumerate() {
            for &(e, _) in face.loops.iter().flatten() {
                sides[e as usize].push(f as u32);
                for end in self.rims[e as usize].ends {
                    let list = &mut at[end as usize];
                    if !list.contains(&&face.surface) {
                        list.push(&face.surface);
                    }
                }
            }
        }
        let mut points = Vec::with_capacity(self.points.len());
        for (p, surfaces) in self.points.iter().zip(&at) {
            let on = settle(*p, surfaces);
            let off = |p: V3| surfaces.iter().map(|s| s.off(p)).fold(0.0, f64::max);
            check(off(*p), off(on), on.dist(*p), "A corner is not on the faces that meet there")?;
            points.push(on);
        }

        // Every line learns first where faces end that go straight along it.
        let mut grids: Vec<Option<Grid>> =
            faces.iter().map(|face| Grid::of(&face.surface, self.pole(face, &points))).collect();
        let mut lines = Vec::new();
        for (face, grid) in faces.iter().zip(&grids) {
            let Some(grid) = grid else { continue };
            let (mut us, mut vs) = (Vec::new(), Vec::new());
            for &(e, _) in face.loops.iter().flatten() {
                let rim = &self.rims[e as usize];
                let track = rim.track(points[rim.ends[0] as usize], points[rim.ends[1] as usize])?;
                let some = [0.11, 0.37, 0.5, 0.83].map(|t| grid.uv(settle(track.at(t), &[&face.surface])));
                let steady = |of: fn(&(f64, f64)) -> f64| some.iter().all(|s| turned(of(&some[0]), of(s)).abs() < 1e-7);
                if steady(|s| s.0) {
                    us.push(some[0].0);
                }
                if steady(|s| s.1) && matches!(face.surface, Surface::Sphere { .. } | Surface::Torus { .. }) {
                    vs.push(some[0].1);
                }
            }
            let (about, tube) = grid.dials();
            let r = match face.surface {
                Surface::Cylinder { r, .. } => r,
                Surface::Torus { major, .. } => major,
                _ => 1.0,
            };
            lines.push((about, NEAR / r, us));
            lines.extend(tube.map(|dial| (dial, NEAR / grid.wide(), vs)));
        }
        registry.learn(&lines);
        for grid in grids.iter_mut().flatten() {
            grid.draw(registry)?;
        }
        Ok(Plan { outline: self, faces, sides, points, grids, step: registry.step() })
    }

    /// The axis to divide a sphere round: that of a circle round the face, so that its points are at
    /// even angles and no pole is on its edge. One that is no great circle is better still.
    fn pole(&self, face: &Joined, points: &[V3]) -> V3 {
        let Surface::Sphere { o, .. } = face.surface else { return V3::Z };
        let mut best = (0, V3::Z);
        for &(e, _) in face.loops.iter().flatten() {
            let rim = &self.rims[e as usize];
            if let Path::Ellipse { frame, major, .. } = &rim.path {
                let rank = 1 + usize::from(frame.o.dist(o) > 1e-6 * major) + usize::from(rim.ends[0] == rim.ends[1]);
                if rank > best.0 {
                    best = (rank, frame.z);
                }
            } else if let (0, Path::Spline(_)) = (best.0, &rim.path) {
                let [a, b] = rim.ends.map(|p| points[p as usize] - o);
                let across = a.cross(b);
                if across.len() > 1e-3 * a.dot(a) {
                    best.1 = across.unit();
                }
            }
        }
        best.1
    }
}

/// An outline with the divisions of its faces.
pub struct Plan<'a> {
    outline: &'a Outline,
    faces: Vec<Joined>,
    /// The faces on both sides of each edge.
    sides: Vec<Vec<u32>>,
    points: Vec<V3>,
    grids: Vec<Option<Grid>>,
    step: f64,
}

impl Plan<'_> {
    pub fn faces(&self) -> usize {
        self.faces.len()
    }

    /// All that the solid depends on besides the outline.
    pub fn divisions(&self) -> Vec<f64> {
        let all = self.grids.iter().flatten().flat_map(|grid| {
            let count = |list: &Vec<f64>| std::iter::once(list.len() as f64).chain(list.clone());
            count(&grid.us).chain(count(&grid.vs)).collect::<Vec<_>>()
        });
        std::iter::once(self.step).chain(all).collect()
    }

    /// The solid it bounds, with its exact boundary. Every number that it is checked by comes from the
    /// surfaces, and from the facets on their own.
    pub fn solid(&self, label: impl Fn(usize) -> Label) -> Result<(Solid, Brep)> {
        let Plan { faces, sides, points, grids, .. } = self;
        let mut pool = Pool::default();
        let ids: Vec<u32> = points.iter().map(|p| pool.add(*p)).collect();
        let mut runs: Vec<Vec<u32>> = Vec::with_capacity(sides.len());
        for (rim, sides) in self.outline.rims.iter().zip(sides) {
            let mut run = Vec::new();
            if let [a, b] = sides[..] {
                let [from, to] = rim.ends.map(|end| points[end as usize]);
                let mut follow = Follow {
                    track: rim.track(from, to)?,
                    surfaces: [a, b].map(|f| &faces[f as usize].surface),
                    grids: [a, b].iter().filter_map(|f| grids[*f as usize].as_ref()).collect(),
                    step: self.step,
                    left: MOST,
                };
                run.push(ids[rim.ends[0] as usize]);
                run.extend(follow.points(from, to)?.into_iter().map(|p| pool.add(p)));
                run.push(ids[rim.ends[1] as usize]);
                run.dedup();
            }
            runs.push(run);
        }

        let mut solid = Solid::default();
        for (f, face) in faces.iter().enumerate() {
            let mut loops: Vec<Vec<u32>> = Vec::new();
            for ring in &face.loops {
                let mut out = Vec::new();
                for &(e, way) in ring {
                    let run = &runs[e as usize];
                    let run: Cow<[u32]> = if way { run.into() } else { run.iter().rev().copied().collect() };
                    if out.last().is_some_and(|p| *p != run[0]) {
                        return broken("The edges round a face do not follow each other.");
                    }
                    out.pop();
                    out.extend(run.iter());
                }
                if out.pop() != out.first().copied() {
                    return broken("The edges round a face do not close.");
                }
                loops.push(out);
            }
            let from = solid.facets.len();
            match &grids[f] {
                None => solid.facets.push(level(face, loops, &pool, f as u32)?),
                Some(grid) => {
                    if face.flip {
                        loops.iter_mut().for_each(|l| l.reverse());
                    }
                    let mut fill = Fill {
                        grid,
                        pool: &mut pool,
                        spots: FxMap::default(),
                        walls: FxMap::default(),
                        floors: FxMap::default(),
                        corners: FxMap::default(),
                        out: Vec::new(),
                        face: f as u32,
                    };
                    fill.run(&loops)?;
                    solid.facets.append(&mut fill.out);
                    if face.flip {
                        solid.facets[from..].iter_mut().for_each(turn);
                    }
                }
            }
            solid.faces.push(Face::new(face.surface.clone(), face.flip, label(f)));
        }
        solid.points = pool.points;
        untwine(&mut solid);
        outside_out(faces, &mut solid);
        solid.check()?;
        let brep = checked(&solid, faces.len())?;
        Ok((solid, brep))
    }
}

/// Some programs write a shell the wrong way round, above all the hollow ones.
fn outside_out(faces: &[Joined], solid: &mut Solid) {
    let count = 1 + faces.iter().map(|f| f.shell).max().unwrap_or(0);
    let shell = |facet: &Facet| faces[facet.face as usize].shell;
    let mut volumes = vec![0.0; count as usize];
    for facet in &solid.facets {
        volumes[shell(facet) as usize] += volume(&solid.points, facet);
    }
    let wrong: Vec<bool> = volumes.iter().enumerate().map(|(i, v)| (*v < 0.0) == (i == 0)).collect();
    for facet in solid.facets.iter_mut().filter(|f| wrong[shell(f) as usize]) {
        turn(facet);
    }
    for (face, joined) in solid.faces.iter_mut().zip(faces) {
        face.flip ^= wrong[joined.shell as usize];
    }
}

/// Two faces that meet along a round edge can both cut across the same bend of it with a triangle. Each
/// is right by itself, but there they would touch. One of them then goes by the point in the bend.
fn untwine(solid: &mut Solid) {
    let mut uses: FxMap<(u32, u32), Vec<u32>> = FxMap::default();
    for (i, facet) in solid.facets.iter().enumerate() {
        for (a, b) in edges_of(&facet.loops) {
            uses.entry(edge_key(a, b)).or_default().push(i as u32);
        }
    }
    let mut taken: std::collections::BTreeSet<(u32, u32)> = uses.keys().copied().collect();
    let mut twice: Vec<(u32, u32)> = uses.iter().filter(|(_, list)| list.len() > 2).map(|(e, _)| *e).collect();
    twice.sort_unstable();
    for (a, b) in twice {
        let runs = |f: &Facet, a: u32, b: u32| edges_of(&f.loops).any(|e| e == (a, b));
        for face in uses[&(a, b)].iter().map(|i| solid.facets[*i as usize].face).collect::<Vec<_>>() {
            let find = |a: u32, b: u32| {
                // A flip before this one can have changed which they are.
                (0..solid.facets.len()).find(|&i| solid.facets[i].face == face && runs(&solid.facets[i], a, b))
            };
            let (Some(i), Some(j)) = (find(a, b), find(b, a)) else { continue };
            let third = |i: usize| match &solid.facets[i].loops[..] {
                [ring] if ring.len() == 3 => ring.iter().copied().find(|p| *p != a && *p != b),
                _ => None,
            };
            let (Some(p), Some(q)) = (third(i), third(j)) else { continue };
            if taken.contains(&edge_key(p, q)) {
                continue;
            }
            let at = |p: u32| solid.points[p as usize];
            let record = &solid.faces[face as usize];
            let made = [[a, q, p], [q, b, p]].map(|t| {
                let [x, y, z] = t.map(at);
                let n = (y - x).cross(z - x);
                let sound =
                    n.len() > 1e-14 && n.dot(record.surface.normal(x)) * if record.flip { -1.0 } else { 1.0 } > 0.0;
                sound.then(|| Facet::new(Flat::through(x, n), vec![t.to_vec()], face))
            });
            if let [Some(one), Some(two)] = made {
                (solid.facets[i], solid.facets[j]) = (one, two);
                taken.insert(edge_key(p, q));
                break;
            }
        }
    }
}

fn volume(points: &[V3], facet: &Facet) -> f64 {
    let mut six = 0.0;
    for ring in &facet.loops {
        let a = points[ring[0] as usize];
        for w in ring[1..].windows(2) {
            six += a.dot(points[w[0] as usize].cross(points[w[1] as usize]));
        }
    }
    six / 6.0
}

fn turn(facet: &mut Facet) {
    facet.flat = facet.flat.flipped();
    facet.loops.iter_mut().for_each(|l| l.reverse());
}

/// A flat face is one facet.
fn level(face: &Joined, mut loops: Vec<Vec<u32>>, pool: &Pool, f: u32) -> Result<Facet> {
    let Surface::Plane { o, n } = face.surface else { return broken("A face is not flat.") };
    let flat = Flat::through(o, if face.flip { -n } else { n });
    let axes = flat.axes();
    let area = |ring: &Vec<u32>| {
        arrange::signed_area(
            ring.iter().map(|p| flatten(axes, pool.points[*p as usize])).collect::<Vec<_>>().into_iter(),
        )
    };
    loops.sort_by(|a, b| area(b).abs().total_cmp(&area(a).abs()));
    let Some(outer) = loops.first() else { return broken("A flat face has no edges to end at.") };
    if loops.iter().any(|l| l.len() < 3) || area(outer) <= 0.0 || loops[1..].iter().any(|l| area(l) >= 0.0) {
        return broken("The edges of a flat face go round it the wrong way.");
    }
    Ok(Facet::new(flat, loops, f))
}

/// Holds a solid to what its own facets say: a face that goes round the wrong side of a sphere has the
/// same edges and closes just as well.
fn checked(solid: &Solid, faces: usize) -> Result<Brep> {
    let brep = Brep::of(solid);
    if brep.faces.len() != faces {
        return broken("Its faces are not in one piece each.");
    }
    if solid.parted().is_some_and(|lumps| lumps.len() != 1) {
        return broken("It is not one body: its shells are not in one another.");
    }
    let rough = solid.facet_volume();
    if !(brep.volume > 0.0 && rough > 0.0) {
        return broken("It has no volume.");
    }
    let mut flat = vec![0.0; faces];
    for ([a, b, c], i) in solid.triangles() {
        let [a, b, c] = [a, b, c].map(|p| solid.points[p as usize]);
        flat[solid.facets[i as usize].face as usize] += 0.5 * (b - a).cross(c - a).len();
    }
    // What lies between a round edge and its chords.
    let mut beside = vec![1e-10; faces];
    for edge in brep.edges.iter().filter(|e| e.curve != EdgeCurve::Line) {
        let more: f64 = edge.points.windows(2).map(|w| 0.01 * w[0].dist(w[1]).powi(2)).sum();
        edge.faces.iter().for_each(|f| beside[*f as usize] += more);
    }
    for (face, beside) in brep.faces.iter().zip(beside) {
        let rough = flat[face.source as usize];
        if !(face.area > 0.0 && (face.area - rough).abs() < 0.1 * face.area + beside) {
            return broken("The area of a face does not come out right.");
        }
    }
    let room = 0.02 * brep.area * brep.area.sqrt();
    if (brep.volume - rough).abs() > room {
        return broken("Its volume does not come out right.");
    }
    Ok(brep)
}
