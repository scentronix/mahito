//! What the curves of a sketch are, and where they meet.

use std::f64::consts::{PI, TAU};

use crate::build::Curve;
use crate::fitted::derived;
use crate::math::{Frame, V2, V3, v2, v3};
use crate::nurbs::NurbsCurve;
use crate::solid::Result;

/// Two curves this close touch.
const TOUCH: f64 = 1e-7;

/// Two points of curves this close are one.
pub const JOIN: f64 = 2e-6;

/// Curves this close all along are one if they meet. Two closed splines that cross are one in Fusion when
/// they are 9e-5 cm apart, and two at 1.1e-4.
pub const ALIKE: f64 = 1e-4;

/// Where Gauss measures a function on 0 to 1, and how much each counts.
const NODES: [(f64, f64); 5] = [
    (0.046_910_077_030_668, 0.118_463_442_528_094_5),
    (0.230_765_344_947_158_5, 0.239_314_335_249_683_2),
    (0.5, 0.284_444_444_444_444_4),
    (0.769_234_655_052_841_5, 0.239_314_335_249_683_2),
    (0.953_089_922_969_332, 0.118_463_442_528_094_5),
];

#[derive(Clone, Debug)]
pub enum Drawn {
    Plain(Curve),
    Oval(Oval),
    /// Its parameter runs from 0 to 1, and it has no weights.
    Spline(NurbsCurve),
}

/// An ellipse, or a part of one. Its angles are those of its parameter.
#[derive(Clone, Copy, Debug)]
pub struct Oval {
    pub c: V2,
    /// To where its parameter is nothing: as long as the first radius, which need not be the longest.
    pub major: V2,
    /// The other radius. Below zero, its parameter goes round to the right.
    pub minor: f64,
    pub start: f64,
    pub sweep: f64,
}

impl Oval {
    /// The other axis, as long as the other radius.
    pub fn across(&self) -> V2 {
        self.major.unit().left() * self.minor
    }

    /// The point at an angle of the parameter, or a derivative there.
    fn turned(&self, angle: f64, order: usize) -> V2 {
        let (s, c) = (angle + order as f64 * PI / 2.0).sin_cos();
        let p = self.major * c + self.across() * s;
        if order == 0 { self.c + p } else { p }
    }

    /// The angle of the parameter for a point, from where it is seen from the centre.
    pub fn angle(&self, p: V2) -> f64 {
        let d = p - self.c;
        (d.dot(self.across()) / self.minor.powi(2)).atan2(d.dot(self.major) / self.major.dot(self.major))
    }

    /// The same with the longer half axis as the first and a parameter that goes round to the left, or the
    /// arc it is where both are as long.
    fn settled(self) -> Drawn {
        let Oval { c, major, minor, start, sweep } = self;
        let (minor, start, sweep) = if minor < 0.0 { (-minor, -start, -sweep) } else { (minor, start, sweep) };
        let long = major.len();
        let full = sweep.abs() > TAU - 1e-9;
        if (long - minor).abs() < 1e-7 * long {
            return Curve::Arc { c, r: long, start: start + major.angle(), sweep }.into();
        }
        let (major, minor, start) =
            if long > minor { (major, minor, start) } else { (major.unit().left() * minor, long, start - PI / 2.0) };
        // Fusion begins a whole one at the far end of its longer axis.
        Drawn::Oval(Oval { c, major, minor, start: if full { -PI.copysign(sweep) } else { start }, sweep })
    }

    /// How far from the centre the ellipse goes in a direction.
    pub fn reach(&self, n: V2) -> f64 {
        v2(self.major.dot(n), self.across().dot(n)).len()
    }
}

impl From<Curve> for Drawn {
    fn from(c: Curve) -> Drawn {
        Drawn::Plain(c)
    }
}

impl Drawn {
    pub fn plain(&self) -> Option<Curve> {
        match self {
            Drawn::Plain(c) => Some(*c),
            _ => None,
        }
    }

    /// How far it turns, in the angle that is its parameter, if it is round.
    pub(crate) fn sweep(&self) -> f64 {
        match self {
            Drawn::Plain(Curve::Arc { sweep, .. }) | Drawn::Oval(Oval { sweep, .. }) => *sweep,
            _ => 0.0,
        }
    }

    pub fn at(&self, t: f64) -> V2 {
        match self {
            Drawn::Plain(c) => c.at(t),
            Drawn::Oval(o) => o.turned(o.start + o.sweep * t, 0),
            Drawn::Spline(s) => {
                let p = s.at(t);
                v2(p.x, p.y)
            }
        }
    }

    /// The first or the second derivative by the parameter.
    fn slope(&self, t: f64, order: usize) -> V2 {
        match self {
            Drawn::Plain(Curve::Line { a, b }) => {
                if order == 1 {
                    *b - *a
                } else {
                    v2(0.0, 0.0)
                }
            }
            Drawn::Plain(Curve::Arc { c, r, start, sweep }) => {
                Oval { c: *c, major: v2(*r, 0.0), minor: *r, start: *start, sweep: *sweep }.slope(t, order)
            }
            Drawn::Oval(o) => o.slope(t, order),
            Drawn::Spline(s) => derived(s, t, order),
        }
    }

    pub fn len(&self) -> f64 {
        if let Drawn::Plain(c) = self {
            return c.len();
        }
        let stops = self.stops();
        let part = |w: &[f64]| {
            NODES.iter().map(|(x, k)| self.slope(w[0] + (w[1] - w[0]) * x, 1).len() * k).sum::<f64>() * (w[1] - w[0])
        };
        stops.windows(2).map(part).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.plain().is_some_and(|c| c.is_empty())
    }

    /// Parameters from 0 to 1, between which it is as good as straight.
    pub fn stops(&self) -> Vec<f64> {
        let even = |from: f64, to: f64, n: usize| (0..n).map(move |i| from + (to - from) * i as f64 / n as f64);
        let mut out: Vec<f64> = match self {
            Drawn::Plain(Curve::Line { .. }) => vec![0.0],
            Drawn::Plain(Curve::Arc { sweep, .. }) | Drawn::Oval(Oval { sweep, .. }) => {
                even(0.0, 1.0, ((sweep.abs() / (PI / 60.0)).ceil() as usize).max(3)).collect()
            }
            Drawn::Spline(s) => {
                let mut knots: Vec<f64> = s.knots.clone();
                knots.dedup();
                let parts = |w: &[f64]| {
                    // As many as it turns: it may turn most in the middle of the span.
                    let runs: Vec<V2> = (0..=8).map(|i| self.slope(w[0] + (w[1] - w[0]) * i as f64 / 8.0, 1)).collect();
                    let turn: f64 = runs.windows(2).map(|r| r[0].cross(r[1]).atan2(r[0].dot(r[1])).abs()).sum();
                    even(w[0], w[1], ((turn / (PI / 60.0)).ceil() as usize).clamp(2, 60))
                };
                knots.windows(2).flat_map(parts).collect()
            }
        };
        out.push(1.0);
        out
    }

    /// The parameter of the nearest point to another.
    pub fn nearest(&self, p: V2) -> f64 {
        self.extreme(p, 1.0)
    }

    pub fn furthest(&self, p: V2) -> f64 {
        self.extreme(p, -1.0)
    }

    fn extreme(&self, p: V2, sign: f64) -> f64 {
        let stops = self.stops();
        let far = |t: f64| self.at(t).dist(p) * sign;
        let all: Vec<f64> = stops.iter().map(|t| far(*t)).collect();
        // From every point that is nearer than its neighbours, for there may be another valley.
        let last = stops.len() - 1;
        let valleys = (0..=last).filter(|&i| (i == 0 || all[i] <= all[i - 1]) && (i == last || all[i] <= all[i + 1]));
        let settled =
            valleys.map(|i| self.valley(p, [stops[i.saturating_sub(1)], stops[(i + 1).min(last)]], stops[i], sign));
        // The first of those that are as near, however the rounding fell.
        settled.reduce(|a, b| if far(b) < far(a) - 1e-9 { b } else { a }).unwrap_or(0.0)
    }

    /// The nearest point between two parameters, from one between them, or with a `sign` below zero the
    /// furthest.
    fn valley(&self, p: V2, [mut low, mut high]: [f64; 2], mut t: f64, sign: f64) -> f64 {
        for _ in 0..60 {
            let own = within(t);
            let (d, dd, gap) = (self.slope(own, 1), self.slope(own, 2), self.at(own) - p);
            let rise = gap.dot(d);
            if rise * sign > 0.0 {
                high = t
            } else {
                low = t
            }
            let next = t - rise / (d.dot(d) + gap.dot(dd));
            let next = if next >= low && next <= high { next } else { 0.5 * (low + high) };
            let step = (next - t).abs();
            t = next;
            if step < 1e-15 {
                break;
            }
        }
        t
    }

    /// How far a point is from the curve, below zero on its right. Past an end of it, how far from that.
    pub fn off(&self, p: V2) -> f64 {
        let t = self.nearest(p);
        let (gap, run) = (p - self.at(t), self.slope(t, 1).unit());
        // Beside the curve the nearest point is square to it, but for the rounding.
        if gap.dot(run).abs() > 1e-9 { gap.len() } else { run.cross(gap) }
    }

    /// Whether it touches another curve all the way from one parameter to another.
    pub fn stays(&self, from: f64, to: f64, by: &Drawn) -> bool {
        [0.0, 0.21, 0.5, 0.79, 1.0].iter().all(|x| {
            let p = self.at(from + (to - from) * x);
            by.at(by.nearest(p)).dist(p) < TOUCH
        })
    }

    /// The direction it runs in at a parameter.
    pub fn run(&self, t: f64) -> V2 {
        self.slope(t, 1).unit()
    }

    /// Its ends, and where it goes furthest to a side, up or down.
    pub fn spread(&self) -> Vec<V2> {
        Stretch { curve: self.clone(), from: 0.0, to: 1.0 }.spread()
    }

    /// A box that all of it is in, and all that is `ALIKE` to it. Curves whose boxes are apart have nothing
    /// to do with each other.
    pub fn room(&self) -> [V2; 2] {
        let (whole, more) = (Chords::of(self).whole, v2(ALIKE, ALIKE));
        [whole.low - more, whole.high + more]
    }

    /// The parameters where it runs straight up or across.
    fn turns(&self) -> Vec<f64> {
        let mut out = Vec::new();
        let stops = self.stops();
        for part in [|v: V2| v.x, |v: V2| v.y] {
            let rise = |t: f64| part(self.slope(t, 1));
            for w in stops.windows(2).filter(|w| rise(w[0]) * rise(w[1]) <= 0.0) {
                let (mut low, mut high) = (w[0], w[1]);
                for _ in 0..50 {
                    let middle = 0.5 * (low + high);
                    *(if rise(low) * rise(middle) > 0.0 { &mut low } else { &mut high }) = middle;
                }
                out.push(low);
            }
        }
        out
    }
}

/// A part of a curve, from one of its parameters to another, which is below the first if it runs the
/// other way. A closed curve begins again after 1 and before 0.
#[derive(Clone, Debug)]
pub struct Stretch {
    pub curve: Drawn,
    pub from: f64,
    pub to: f64,
}

impl From<Drawn> for Stretch {
    fn from(curve: Drawn) -> Stretch {
        Stretch { curve, from: 0.0, to: 1.0 }
    }
}

impl From<Curve> for Stretch {
    fn from(c: Curve) -> Stretch {
        Stretch { curve: c.into(), from: 0.0, to: 1.0 }
    }
}

impl Stretch {
    /// The same with only as much of the curve as it is a part of. A spline stays whole.
    pub fn settled(self) -> Stretch {
        let (from, wide) = (self.from, self.to - self.from);
        let whole = from == 0.0 && wide == 1.0;
        let curve = match self.curve {
            Drawn::Plain(c) if whole => c.into(),
            Drawn::Plain(Curve::Line { .. }) => Curve::Line { a: self.at(from), b: self.at(self.to) }.into(),
            Drawn::Plain(Curve::Arc { c, r, start, sweep }) => {
                Curve::Arc { c, r, start: start + sweep * from, sweep: sweep * wide }.into()
            }
            Drawn::Oval(o) => Oval { start: o.start + o.sweep * from, sweep: o.sweep * wide, ..o }.settled(),
            Drawn::Spline(_) => return self,
        };
        Stretch { curve, from: 0.0, to: 1.0 }
    }

    /// The line or arc it is, if it is one.
    pub fn plain(&self) -> Option<Curve> {
        self.curve.plain()
    }

    pub fn start(&self) -> V2 {
        self.at(self.from)
    }

    pub fn end(&self) -> V2 {
        self.at(self.to)
    }

    pub fn reversed(&self) -> Stretch {
        match &self.curve {
            Drawn::Plain(c) => c.reversed().into(),
            _ => Stretch { from: self.to, to: self.from, ..self.clone() }.settled(),
        }
    }

    /// The area between it and the origin, by Green's theorem.
    pub(crate) fn swept_area(&self) -> f64 {
        self.plain().map_or_else(|| self.moments().0, |c| c.swept_area())
    }

    /// The same in other coordinates of the plane, which keep its shape.
    pub(crate) fn mapped(&self, map: impl Fn(V2) -> V2, mirrored: bool) -> Stretch {
        let curve = match &self.curve {
            Drawn::Plain(c) => c.mapped(map, mirrored).into(),
            Drawn::Oval(o) => {
                let c = map(o.c);
                let minor = if mirrored { -o.minor } else { o.minor };
                Oval { c, major: map(o.c + o.major) - c, minor, ..*o }.settled()
            }
            Drawn::Spline(s) => {
                let points = s.points.iter().map(|p| map(v2(p.x, p.y))).map(|p| v3(p.x, p.y, 0.0)).collect();
                Drawn::Spline(NurbsCurve { points, ..s.clone() })
            }
        };
        Stretch { curve, ..*self }
    }

    /// Whether it is all of a closed curve.
    pub fn is_round(&self) -> bool {
        (self.to - self.from).abs() > 1.0 - 1e-9 && self.start().dist(self.end()) < JOIN
    }

    /// It as a B-spline in the plane where z is nothing. Of a spline that is all of it, unless `cut`: then
    /// only its part.
    pub(crate) fn spline(&self, cut: bool) -> Result<NurbsCurve> {
        Ok(match &self.curve {
            Drawn::Plain(Curve::Line { a, b }) => NurbsCurve::line(v3(a.x, a.y, 0.0), v3(b.x, b.y, 0.0)),
            Drawn::Plain(Curve::Arc { c, r, start, sweep }) => {
                NurbsCurve::arc(&Frame::translation(v3(c.x, c.y, 0.0)), *r, *start, *sweep)
            }
            Drawn::Oval(o) => {
                let [c, x, y] = [o.c, o.major, o.across()].map(|p| v3(p.x, p.y, 0.0));
                NurbsCurve::arc(&Frame { o: c, x, y, z: V3::Z }, 1.0, o.start, o.sweep)
            }
            Drawn::Spline(s) if cut => s.part(self.from, self.to),
            Drawn::Spline(s) => s.clone(),
        })
    }

    /// The point at a parameter of the curve.
    pub fn at(&self, t: f64) -> V2 {
        match &self.curve {
            Drawn::Plain(c) => c.at(t),
            curve => curve.at(within(t)),
        }
    }

    fn has(&self, t: f64) -> bool {
        t > self.from.min(self.to) && t < self.from.max(self.to)
    }

    /// Parameters of the curve, between which it is as good as straight.
    pub fn stops(&self) -> Vec<f64> {
        let own = self.curve.stops();
        // Its ends are often also stops of the curve, but for the rounding.
        let end =
            |t: f64| [self.from, self.to].iter().any(|e| (t - e).abs() < 1e-2 && self.at(t).dist(self.at(*e)) < JOIN);
        let mut out: Vec<f64> = [-1.0, 0.0, 1.0].iter().flat_map(|k| own.iter().map(move |t| t + k)).collect();
        out.retain(|t| self.has(*t) && !end(*t));
        out.extend([self.from, self.to]);
        out.sort_by(f64::total_cmp);
        out.dedup();
        if self.from > self.to {
            out.reverse();
        }
        out
    }

    /// The straight pieces it is taken as.
    pub fn chords(&self, stops: &[f64]) -> Vec<Curve> {
        stops.windows(2).map(|w| Curve::Line { a: self.at(w[0]), b: self.at(w[1]) }).collect()
    }

    /// How far to the right it is where it passes a height.
    pub fn level(&self, stops: &[f64], y: f64) -> Vec<f64> {
        let above = |t: f64| self.at(t).y > y;
        let passes = stops.windows(2).filter(|w| above(w[0]) != above(w[1]));
        let pass = |w: &[f64]| {
            let (mut from, mut to) = (w[0], w[1]);
            for _ in 0..50 {
                let middle = 0.5 * (from + to);
                *(if above(middle) == above(from) { &mut from } else { &mut to }) = middle;
            }
            self.at(from).x
        };
        passes.map(pass).collect()
    }

    /// Its ends, and where it goes furthest to a side, up or down.
    pub fn spread(&self) -> Vec<V2> {
        let turns = self.curve.turns().into_iter().flat_map(|t| [t - 1.0, t, t + 1.0]).filter(|t| self.has(*t));
        [self.from, self.to].into_iter().chain(turns).map(|t| self.at(t)).collect()
    }

    /// Goes on along another stretch of the same curve, if that begins where this one ends.
    pub fn join(&mut self, next: &Stretch) -> bool {
        let shift = (self.to - next.from).round();
        let on = (self.to - next.from - shift).abs() < 1e-9 && (self.to > self.from) == (next.to > next.from);
        if on {
            self.to = next.to + shift;
        }
        on
    }

    /// What it adds to the area of what is on its left, and that area times where its centroid is.
    pub fn moments(&self) -> (f64, V2) {
        let (mut area, mut sum) = (0.0, v2(0.0, 0.0));
        for w in self.stops().windows(2) {
            for (x, k) in NODES {
                let t = w[0] + (w[1] - w[0]) * x;
                let p = self.at(t);
                let k = p.cross(self.curve.slope(within(t), 1)) * k * (w[1] - w[0]);
                area += k * 0.5;
                sum = sum + p * (k / 3.0);
            }
        }
        (area, sum)
    }

    /// Whether another stretch lies on it, no further off than `room`.
    fn holds(&self, other: &Stretch, room: f64) -> bool {
        (1..16).all(|i| {
            let p = other.at(other.from + (other.to - other.from) * f64::from(i) / 16.0);
            let t = self.curve.nearest(p);
            let near = |t: f64| self.has(t) || t == self.from || t == self.to;
            (near(t) || near(t + 1.0)) && self.at(t).dist(p) < room
        })
    }

    /// Whether another stretch with the same ends is the same.
    pub fn is(&self, other: &Stretch) -> bool {
        self.holds(other, JOIN)
    }

    fn is_straight(&self) -> bool {
        matches!(self.curve, Drawn::Plain(Curve::Line { .. }))
    }
}

/// Whether two curves are one on the other from end to end. Of two closed ones that don't meet, one is
/// inside the other, however close they are.
pub fn alike(a: &Drawn, b: &Drawn) -> bool {
    let (near, whole) = (|p: V2, q: V2| p.dist(q) < JOIN, |c: &Drawn| Stretch::from(c.clone()));
    let ([p, q], [r, s]) = ([a.at(0.0), a.at(1.0)], [b.at(0.0), b.at(1.0)]);
    let ends = if near(p, q) { near(r, s) } else { (near(p, r) && near(q, s)) || (near(p, s) && near(q, r)) };
    let close = ends && whole(a).holds(&whole(b), ALIKE) && whole(b).holds(&whole(a), ALIKE);
    close && (!near(p, q) || !apart(a, b))
}

/// Whether a closed curve stays on one side of another without touching it. For curves this close that is
/// far less work than where they meet.
fn apart(a: &Drawn, b: &Drawn) -> bool {
    let off = |t: f64| b.off(a.at(within(t)));
    let stops = a.stops();
    let offs: Vec<f64> = stops.iter().map(|t| off(*t)).collect();
    if offs.iter().any(|o| o.signum() != offs[0].signum()) {
        return false;
    }
    let Some(k) = (0..offs.len()).min_by(|i, j| offs[*i].abs().total_cmp(&offs[*j].abs())) else { return false };
    // Closest it is beside where it is closest of these.
    let last = stops.len() - 1;
    let mut low = if k == 0 { stops[last - 1] - 1.0 } else { stops[k - 1] };
    let mut high = if k == last { stops[1] + 1.0 } else { stops[k + 1] };
    for _ in 0..40 {
        let (t, u) = (low + (high - low) / 3.0, high - (high - low) / 3.0);
        if off(t).abs() < off(u).abs() { high = u } else { low = t }
    }
    let least = off(0.5 * (low + high));
    least.abs() > TOUCH && least.signum() == offs[0].signum()
}

/// A parameter past the ends of a closed curve as one of its own.
fn within(t: f64) -> f64 {
    if (0.0..=1.0).contains(&t) { t } else { t.rem_euclid(1.0) }
}

/// Where to cut stretches of curves that only meet at their ends, so that the straight pieces between
/// the cuts do not cross either, however close two of them run side by side. None if some do, which then
/// meet elsewhere too.
pub fn cuts(of: &[Stretch]) -> Option<Vec<Vec<f64>>> {
    let mut cuts: Vec<Vec<f64>> = of.iter().map(Stretch::stops).collect();
    let chords = |cuts: &[Vec<f64>]| -> Vec<Chords> {
        of.iter().zip(cuts).map(|(s, stops)| Chords::between(|t| s.at(t), stops.clone())).collect()
    };
    let boxes = chords(&cuts);
    let near: Vec<Vec<usize>> = (0..of.len())
        .map(|i| (0..of.len()).filter(|&j| i != j && boxes[i].whole.near(&boxes[j].whole)).collect())
        .collect();
    // The parameter on another where it is nearest, between two of its cuts.
    let beside = |j: usize, w: &[f64], p: V2| of[j].curve.valley(p, [w[0], w[1]], 0.5 * (w[0] + w[1]), 1.0);
    // This close to another there is no telling on which side of it a cut would be, and then those that run
    // beside the two are not cut there either.
    let clear = |i: usize, t: f64| {
        let (mut seen, mut next) = (vec![i], vec![(i, of[i].at(t), of[i].curve.run(within(t)))]);
        while let Some((i, p, run)) = next.pop() {
            let here = Bounds { low: p, high: p };
            for &j in &near[i] {
                let by = boxes[j].stops.windows(2).zip(&boxes[j].boxes).filter(|(_, two)| two.near(&here));
                for u in by.map(|(w, _)| beside(j, w, p)) {
                    let q = of[j].at(u);
                    if q.dist(p) < 2.0 * TOUCH {
                        return false;
                    }
                    let along = of[j].curve.run(within(u));
                    // What is nearest at an end of the other goes on from there, and does not run beside it.
                    let square = (p - q).dot(along).abs() < JOIN;
                    if square && !seen.contains(&j) && run.cross(along).abs() < 0.1 {
                        seen.push(j);
                        next.push((j, q, along));
                    }
                }
            }
        }
        true
    };
    for (i, own) in cuts.iter_mut().enumerate() {
        let ends = [of[i].from, of[i].to];
        own.retain(|t| ends.contains(t) || clear(i, *t));
    }
    let add = |cuts: &mut Vec<Vec<f64>>, i: usize, t: f64| {
        let (at, p) = (cuts[i].partition_point(|c| *c < t), of[i].at(t));
        let apart = |c: Option<&f64>| c.is_some_and(|c| of[i].at(*c).dist(p) > JOIN);
        let new = apart(cuts[i].get(at)) && apart(at.checked_sub(1).and_then(|k| cuts[i].get(k)));
        if new && !of[i].is_straight() && clear(i, t) {
            cuts[i].insert(at, t);
        }
    };
    // Beside each other they are cut at the same places.
    let own = chords(&cuts);
    for (i, near) in near.iter().enumerate() {
        for &j in near {
            for (v, one) in own[i].stops.windows(2).zip(&own[i].boxes) {
                for (w, _) in own[j].stops.windows(2).zip(&own[j].boxes).filter(|(_, two)| one.near(two)) {
                    v.iter().for_each(|t| add(&mut cuts, j, beside(j, w, of[i].at(*t))));
                }
            }
        }
    }
    // Two that have both ends in common and no cut are told apart where they are furthest from each other.
    for (i, near) in near.iter().enumerate() {
        for &j in near.iter().filter(|j| **j > i) {
            if cuts[i].len() > 2 || cuts[j].len() > 2 {
                continue;
            }
            let meet = |s: f64, t: f64| of[i].at(s).dist(of[j].at(t)) < JOIN;
            let ends = |a: f64, b: f64| meet(of[i].from, a) && meet(of[i].to, b);
            if ends(of[j].from, of[j].to) || ends(of[j].to, of[j].from) {
                let off = |t: f64| (t, of[j].curve.off(of[i].at(t)).abs());
                let far = (1..16).map(|k| off(of[i].from + (of[i].to - of[i].from) * f64::from(k) / 16.0));
                let t = far.max_by(|p, q| p.1.total_cmp(&q.1)).map_or(of[i].from, |p| p.0);
                let u = beside(j, &[of[j].from, of[j].to], of[i].at(t));
                add(&mut cuts, i, t);
                add(&mut cuts, j, u);
            }
        }
    }
    // Where that was not enough, they are cut finer.
    let mut crossed = Vec::new();
    for _ in 0..16 {
        let now = chords(&cuts);
        let mut more = Vec::new();
        crossed.clear();
        for (i, near) in near.iter().enumerate() {
            for &j in near.iter().filter(|j| **j > i) {
                for (v, one) in now[i].stops.windows(2).zip(&now[i].boxes) {
                    for (w, _) in now[j].stops.windows(2).zip(&now[j].boxes).filter(|(_, two)| one.near(two)) {
                        if cross([v[0], v[1]].map(|t| of[i].at(t)), [w[0], w[1]].map(|t| of[j].at(t))) {
                            crossed.push([(i, [v[0], v[1]], j), (j, [w[0], w[1]], i)]);
                            let (t, u) = (0.5 * (v[0] + v[1]), 0.5 * (w[0] + w[1]));
                            let there = [(j, beside(j, w, of[i].at(t))), (i, beside(i, v, of[j].at(u)))];
                            more.extend([(i, t), (j, u)].into_iter().chain(there));
                        }
                    }
                }
            }
        }
        if more.is_empty() {
            break;
        }
        more.into_iter().for_each(|(i, t)| add(&mut cuts, i, t));
    }
    // Where they touch, the straight pieces may cross that little. The curves do if each has the other on both
    // sides.
    let passes = |(i, w, j): (usize, [f64; 2], usize)| {
        let [p, q] = w.map(|t| of[j].curve.off(of[i].at(t)));
        p * q < 0.0 && p.abs().min(q.abs()) > 2.0 * TOUCH
    };
    (!crossed.into_iter().any(|both| both.into_iter().all(passes))).then_some(cuts)
}

/// Whether two straight pieces cross between their ends.
fn cross([a, b]: [V2; 2], [c, d]: [V2; 2]) -> bool {
    let sides = |a: V2, b: V2, c: V2, d: V2| (b - a).cross(c - a) * (b - a).cross(d - a) < 0.0;
    let joined = [a, b].iter().any(|p| p.dist(c) < JOIN || p.dist(d) < JOIN);
    !joined && sides(a, b, c, d) && sides(c, d, a, b)
}

impl Oval {
    fn slope(&self, t: f64, order: usize) -> V2 {
        self.turned(self.start + self.sweep * t, order) * self.sweep.powi(order as i32)
    }
}

/// The parameters where two curves meet, on each, of which one or both are more than an arc. Where they
/// touch that is once, and where they lie on each other it is at the ends of what they share.
pub fn meets(a: &Drawn, b: &Drawn) -> Vec<(f64, f64)> {
    // Each with how well it is known: an end on the other curve, or where they touch, or cross.
    let mut found: Vec<(u8, f64, f64)> = Vec::new();
    for t in [0.0, 1.0] {
        let u = b.nearest(a.at(t));
        if a.at(t).dist(b.at(u)) < TOUCH {
            found.push((0, t, u));
        }
        let u = a.nearest(b.at(t));
        if b.at(t).dist(a.at(u)) < TOUCH {
            found.push((0, u, t));
        }
    }
    let (p, q) = (Chords::of(a), Chords::of(b));
    for (i, one) in p.boxes.iter().enumerate() {
        for (j, two) in q.boxes.iter().enumerate() {
            if one.near(two) {
                let (v, w) = ([p.stops[i], p.stops[i + 1]], [q.stops[j], q.stops[j + 1]]);
                let within = (p.around(i), q.around(j));
                let mut look = |at: (f64, f64), touch: bool| {
                    found.extend(settle(a, b, at, within, touch).map(|(t, u)| (2 - u8::from(touch), t, u)));
                };
                look((p.middle(i), q.middle(j)), false);
                look((p.middle(i), q.middle(j)), true);
                // Side by side they can cross twice here, once on each side of where they are closest.
                let (d, e) = (a.at(v[1]) - a.at(v[0]), b.at(w[1]) - b.at(w[0]));
                if d.cross(e).abs() < 0.3 * d.len() * e.len() {
                    v.iter().flat_map(|t| w.iter().map(move |u| (*t, *u))).for_each(|at| look(at, false));
                }
            }
        }
    }
    found.sort_by(|p, q| p.1.total_cmp(&q.1).then(p.2.total_cmp(&q.2)));
    // What is found all along where they stay this close is one place, or one stretch that they share.
    let mut out = Vec::new();
    for run in found.chunk_by(|p, q| a.stays(p.1, q.1, b)) {
        let best = run.iter().map(|f| f.0).min().unwrap_or(0);
        let middle = 0.5 * (run[0].1 + run[run.len() - 1].1);
        let known = run.iter().filter(|f| f.0 == best);
        let kept: Vec<_> = if best == 0 {
            known.collect()
        } else {
            known.min_by(|p, q| (p.1 - middle).abs().total_cmp(&(q.1 - middle).abs())).into_iter().collect()
        };
        // One of them may pass there more than once.
        let here = |f: &&(u8, f64, f64)| kept.iter().any(|k| a.at(k.1).dist(a.at(f.1)) < JOIN);
        out.extend(run.iter().filter(here).map(|f| (f.1, f.2)));
    }
    out
}

/// A part that two curves share: the parameters on each where it begins and where it ends.
pub type Part = [(f64, f64); 2];

/// The parts where two curves lie on each other but for a little, as a part of one does that was typed in
/// to a few decimals. `met` is where they meet.
pub fn shared(a: &Drawn, b: &Drawn, met: &[(f64, f64)]) -> Vec<Part> {
    let gap = |t: f64, u: f64| a.at(t).dist(b.at(u));
    // Where a closed one begins is no end, but its parameters go no further.
    let [round_a, round_b] = [a, b].map(|c| c.at(0.0).dist(c.at(1.0)) < JOIN);
    let ends =
        [0.0, 1.0].into_iter().flat_map(|t| [(t, b.nearest(a.at(t)), round_a), (a.nearest(b.at(t)), t, round_b)]);
    let ends = ends.filter(|(t, u, _)| gap(*t, *u) < ALIKE).map(|(t, _, round)| (t, round));
    let mut on: Vec<(f64, bool)> = met.iter().map(|(t, _)| (*t, false)).chain(ends).collect();
    on.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
    on.dedup_by(|(t, more), (s, round)| {
        let same = a.at(*t).dist(a.at(*s)) < JOIN && *t - *s < 0.5;
        *round &= !same || *more;
        same
    });
    if let (true, [first, .., last]) = (round_a, &mut on[..]) {
        (first.1, last.1) = (first.1 && last.1, first.1 && last.1);
    }
    // Of two closed ones that don't meet, one is inside the other.
    if on.iter().all(|(_, round)| *round) {
        return Vec::new();
    }
    // From one of these to the next, with how far they are apart there.
    let step = |w: &[(f64, bool)]| {
        let w = [w[0].0, w[1].0];
        let all: Vec<(f64, f64)> =
            (1..16).map(|i| w[0] + (w[1] - w[0]) * f64::from(i) / 16.0).map(|t| (t, b.nearest(a.at(t)))).collect();
        // Where a closed one begins it also ends.
        let end = |t: f64, by: f64| {
            let u = b.nearest(a.at(t));
            let same = [0.0, 1.0].into_iter().filter(|v| b.at(*v).dist(b.at(u)) < JOIN);
            same.fold(u, |u, v| if (v - by).abs() < (u - by).abs() { v } else { u })
        };
        let (from, to) = (end(w[0], all[0].1), end(w[1], all[14].1));
        let back = (1..16).map(|i| b.at(from + (to - from) * f64::from(i) / 16.0)).map(|p| a.at(a.nearest(p)).dist(p));
        let most = all.iter().map(|(t, u)| gap(*t, *u)).chain(back).fold(0.0, f64::max);
        (most < ALIKE).then_some(([(w[0], from), (w[1], to)], most))
    };
    let mut steps: Vec<_> = on.windows(2).map(step).collect();
    let n = steps.len();
    for _ in 0..4 {
        for (i, _) in on.iter().enumerate().filter(|(_, (_, round))| *round) {
            let beside = if i == 0 || i == n { [n.saturating_sub(1), 0] } else { [i - 1, i] };
            if n > 0 && beside.iter().any(|k| steps[*k].is_none()) {
                beside.iter().for_each(|k| steps[*k] = None);
            }
        }
    }
    let mut out: Vec<(Part, f64)> = Vec::new();
    for (next, most) in steps.into_iter().flatten() {
        match out.last_mut() {
            Some((last, before)) if last[1] == next[0] => (last[1], *before) = (next[1], before.max(most)),
            _ => out.push((next, most)),
        }
    }
    // What a line cuts off a curve is thicker for its length than what is between two that should be one.
    let long = |[from, to]: &Part| a.at(from.0).dist(a.at(0.5 * (from.0 + to.0))) * 2.0;
    out.retain(|(ends, most)| long(ends) > 2.0 * JOIN && *most < JOIN.max(long(ends) * 1e-4));
    out.into_iter().map(|(ends, _)| ends).collect()
}

/// The parameters where a curve crosses itself, each with the other of the same point.
pub fn knots(a: &Drawn) -> Vec<(f64, f64)> {
    let p = Chords::of(a);
    let mut out = Vec::new();
    for i in 0..p.boxes.len() {
        for j in i + 2..p.boxes.len() {
            if p.boxes[i].near(&p.boxes[j]) {
                let found = settle(a, a, (p.middle(i), p.middle(j)), (p.around(i), p.around(j)), false);
                // Where a closed one begins it does not cross itself.
                out.extend(found.filter(|(t, u)| u - t > 1e-6 && (*t > 1e-6 || *u < 1.0 - 1e-6)));
            }
        }
    }
    out
}

/// Newton's method for where two curves cross, or where they touch: there they run side by side, and
/// the way from one to the other is across.
fn settle(a: &Drawn, b: &Drawn, at: (f64, f64), within: ([f64; 2], [f64; 2]), touch: bool) -> Option<(f64, f64)> {
    let (mut t, mut u) = at;
    for _ in 0..30 {
        let gap = a.at(t) - b.at(u);
        let (d, e) = (a.slope(t, 1), b.slope(u, 1));
        let (r, by_t, by_u) = if touch {
            let (dd, ee) = (a.slope(t, 2), b.slope(u, 2));
            (v2(d.cross(e), gap.dot(d)), v2(dd.cross(e), d.dot(d) + gap.dot(dd)), v2(d.cross(ee), -e.dot(d)))
        } else {
            (gap, d, -e)
        };
        let det = by_t.cross(by_u);
        let (dt, du) = (r.cross(by_u) / det, by_t.cross(r) / det);
        if !dt.is_finite() || !du.is_finite() || dt.abs() > 1.0 || du.abs() > 1.0 {
            return None;
        }
        (t, u) = (t - dt, u - du);
        if dt.abs() < 1e-14 && du.abs() < 1e-14 {
            break;
        }
    }
    let inside = |t: f64, w: [f64; 2]| t >= w[0] - 1e-9 && t <= w[1] + 1e-9;
    if !inside(t, within.0) || !inside(u, within.1) {
        return None;
    }
    let (t, u) = (t.clamp(0.0, 1.0), u.clamp(0.0, 1.0));
    (a.at(t).dist(b.at(u)) < TOUCH).then_some((t, u))
}

/// A curve as straight pieces, each with a box that all of the curve there is in.
struct Chords {
    stops: Vec<f64>,
    boxes: Vec<Bounds>,
    whole: Bounds,
}

struct Bounds {
    low: V2,
    high: V2,
}

impl Bounds {
    fn near(&self, o: &Bounds) -> bool {
        self.low.x <= o.high.x && o.low.x <= self.high.x && self.low.y <= o.high.y && o.low.y <= self.high.y
    }
}

impl Chords {
    fn of(curve: &Drawn) -> Chords {
        Chords::between(|t| curve.at(t), curve.stops())
    }

    fn between(at: impl Fn(f64) -> V2, stops: Vec<f64>) -> Chords {
        let of = |w: &[f64]| {
            let (p, q) = (at(w[0]), at(w[1]));
            // It turns by 3 degrees between them, 10 where a spline turns fastest, and then bulges by 0.02
            // of their distance at most.
            let room = p.dist(q) * 0.1 + TOUCH;
            Bounds {
                low: v2(p.x.min(q.x) - room, p.y.min(q.y) - room),
                high: v2(p.x.max(q.x) + room, p.y.max(q.y) + room),
            }
        };
        let boxes: Vec<Bounds> = stops.windows(2).map(of).collect();
        let far = |of: fn(&Bounds) -> V2, far: fn(f64, f64) -> f64| {
            boxes.iter().map(of).reduce(|p, q| v2(far(p.x, q.x), far(p.y, q.y))).unwrap_or(v2(0.0, 0.0))
        };
        let whole = Bounds { low: far(|b| b.low, f64::min), high: far(|b| b.high, f64::max) };
        Chords { stops, boxes, whole }
    }

    fn middle(&self, i: usize) -> f64 {
        0.5 * (self.stops[i] + self.stops[i + 1])
    }

    /// The parameters of a piece and of those beside it.
    fn around(&self, i: usize) -> [f64; 2] {
        [self.stops[i.saturating_sub(1)], self.stops[(i + 2).min(self.stops.len() - 1)]]
    }
}

/// The angle that is the same one from 0 up to a whole turn.
pub fn round(angle: f64) -> f64 {
    let turn = angle.rem_euclid(TAU);
    if turn > TAU - 1e-12 { 0.0 } else { turn }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_those_fusion_measures() {
        let round = |c: V2, major: V2, minor: f64, start: f64, sweep: f64| Oval { c, major, minor, start, sweep };
        let zero = v2(0.0, 0.0);
        for (oval, len) in [
            (round(zero, v2(3.0, 0.0), 1.0, 0.0, TAU), 13.364_893_220_625_163),
            (round(v2(1.0, 2.0), v2(3.0, 1.0), 1.239_374_905_643_894_3, 0.0, TAU), 14.496_239_576_466_422),
            (round(zero, v2(3.0, 0.0), 1.0, 0.5, 1.2), 3.097_582_610_585_203_3),
            (round(v2(1.0, 2.0), v2(3.0, 1.0), 1.581_138_830_084_19, 0.3, 2.5), 6.595_356_767_458_338),
        ] {
            assert!((Drawn::Oval(oval).len() - len).abs() < 1e-8, "{} is not {len}", Drawn::Oval(oval).len());
        }
    }
}
