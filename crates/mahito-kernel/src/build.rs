//! Builds solids from profiles: extrusions and revolutions.

use std::f64::consts::TAU;

use crate::arrange;
use crate::math::{Frame, V2, V3, WELD, v2, v3};
use crate::solid::{Back, Face, Facet, KernelError, Label, Pool, Result, Solid};
use crate::surface::{Flat, Surface};

/// Facets round a full turn. A multiple of 8, so quarter and eighth turns fall on facet edges.
const TURN: usize = 72;

/// One curve of a profile, in the profile's plane. An arc turns from `start` by `sweep`, to the
/// left when positive; a full turn is a circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Line { a: V2, b: V2 },
    Arc { c: V2, r: f64, start: f64, sweep: f64 },
}

impl Curve {
    pub fn circle(c: V2, r: f64) -> Curve {
        Curve::Arc { c, r, start: 0.0, sweep: TAU }
    }

    pub fn is_circle(&self) -> bool {
        matches!(self, Curve::Arc { sweep, .. } if sweep.abs() > TAU - 1e-9)
    }

    pub fn at(&self, t: f64) -> V2 {
        match *self {
            Curve::Line { a, b } => a + (b - a) * t,
            Curve::Arc { c, r, start, sweep } => {
                let (s, k) = (start + sweep * t).sin_cos();
                c + v2(k, s) * r
            }
        }
    }

    pub fn reversed(&self) -> Curve {
        match *self {
            Curve::Line { a, b } => Curve::Line { a: b, b: a },
            Curve::Arc { c, r, start, sweep } => Curve::Arc { c, r, start: start + sweep, sweep: -sweep },
        }
    }

    pub fn len(&self) -> f64 {
        match *self {
            Curve::Line { a, b } => a.dist(b),
            Curve::Arc { r, sweep, .. } => r * sweep.abs(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() < WELD
    }

    /// The area between the curve and the origin, by Green's theorem.
    fn swept_area(&self) -> f64 {
        match *self {
            Curve::Line { a, b } => a.cross(b) * 0.5,
            Curve::Arc { c, r, sweep, .. } => 0.5 * (r * r * sweep + c.cross(self.at(1.0) - self.at(0.0))),
        }
    }

    pub(crate) fn mapped(&self, map: impl Fn(V2) -> V2, mirrored: bool) -> Curve {
        match *self {
            Curve::Line { a, b } => Curve::Line { a: map(a), b: map(b) },
            Curve::Arc { c, r, sweep, .. } => {
                let centre = map(c);
                Curve::Arc {
                    c: centre,
                    r,
                    start: (map(self.at(0.0)) - centre).angle(),
                    sweep: if mirrored { -sweep } else { sweep },
                }
            }
        }
    }
}

/// A closed chain of curves, each with the label its side face gets.
pub type Loop = Vec<(Curve, Label)>;

/// A profile: an outer loop counter-clockwise and its holes clockwise.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub loops: Vec<Loop>,
}

pub fn loop_area(curves: &Loop) -> f64 {
    curves.iter().map(|(c, _)| c.swept_area()).sum()
}

pub(crate) fn reversed(curves: &Loop) -> Loop {
    curves.iter().rev().map(|(c, l)| (c.reversed(), l.clone())).collect()
}

/// Whether a curve goes on in the one after it, as one line or round one circle, and not back over itself.
pub fn goes_on(one: &Curve, next: &Curve) -> bool {
    match (*one, *next) {
        // Fusion takes directions for one up to 1e-10, however long the lines are.
        (Curve::Line { a, b }, Curve::Line { a: p, b: q }) => {
            let (d, e) = ((b - a).unit(), (q - p).unit());
            d.cross(e).abs() < 1e-10 && d.dot(e) > 0.0
        }
        // And circles up to 1e-6 cm, which the weld is too.
        (Curve::Arc { c, r, sweep, .. }, Curve::Arc { c: d, r: s, sweep: more, .. }) => {
            c.dist(d) < WELD && (r - s).abs() < WELD && sweep * more > 0.0
        }
        _ => false,
    }
}

/// The curve that the pieces of a chain are parts of, if they are of one. Each is held against the first, or
/// many short lines round a bend would be one.
fn whole(pieces: &[(Curve, Label)]) -> Option<Curve> {
    let (first, last) = (pieces.first()?.0, pieces.last()?.0);
    pieces.iter().all(|(c, _)| goes_on(&first, c)).then(|| match first {
        Curve::Line { a, .. } => Curve::Line { a, b: last.at(1.0) },
        Curve::Arc { c, r, start, .. } => {
            let turn = |piece: &Curve| if let Curve::Arc { sweep, .. } = *piece { sweep } else { 0.0 };
            Curve::Arc { c, r, start, sweep: pieces.iter().map(|(c, _)| turn(c)).sum() }
        }
    })
}

/// The loop, or the chain that does not close, with what is one curve in one piece. It gets the names of all of them,
/// `c3+c5`, in the order they were drawn in, so that it is the same wherever the loop begins.
pub(crate) fn joined(mut curves: Loop, closed: bool) -> Loop {
    let n = curves.len();
    let goes_on = |i: usize| goes_on(&curves[i].0, &curves[(i + 1) % n].0);
    if n < 2 || !(0..n - usize::from(!closed)).any(goes_on) {
        return curves;
    }
    // What goes on across the end of the loop is where it begins.
    let tail = if closed { (1..n).take_while(|k| goes_on(n - k)).count() } else { 0 };
    curves.rotate_right(tail);
    let mut out = Loop::new();
    let mut rest = &curves[..];
    while let Some(first) = rest.first() {
        let (mut side, mut count) = (first.0, 1);
        while let Some(longer) = rest.get(..=count).and_then(whole) {
            (side, count) = (longer, count + 1);
        }
        let (pieces, after) = rest.split_at(count);
        let mut names: Vec<&str> = pieces.iter().map(|(_, name)| &**name).collect();
        names.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
        out.push((side, if count == 1 { first.1.clone() } else { names.join("+").into() }));
        rest = after;
    }
    if let [(Curve::Arc { sweep, .. }, _)] = &mut out[..]
        && closed
    {
        *sweep = TAU.copysign(*sweep);
    }
    // The whole arc ends a hair from where the last piece did, and the line after it has to begin there: from
    // 2e-8 on its edges would be no lines any more.
    for i in 0..out.len() - usize::from(!closed) {
        let next = (i + 1) % out.len();
        match [out[i].0, out[next].0] {
            [arc @ Curve::Arc { .. }, Curve::Line { b, .. }] => out[next].0 = Curve::Line { a: arc.at(1.0), b },
            [Curve::Line { a, .. }, arc @ Curve::Arc { .. }] => out[i].0 = Curve::Line { a, b: arc.at(0.0) },
            _ => {}
        }
    }
    out
}

impl Profile {
    /// From one loop per boundary, in any direction: the largest is the outside.
    pub fn new(mut loops: Vec<Loop>) -> Profile {
        loops.sort_by(|a, b| loop_area(b).abs().total_cmp(&loop_area(a).abs()));
        for (i, curves) in loops.iter_mut().enumerate() {
            if (loop_area(curves) > 0.0) != (i == 0) {
                *curves = reversed(curves);
            }
        }
        Profile { loops }
    }

    pub fn area(&self) -> f64 {
        self.loops.iter().map(loop_area).sum()
    }

    pub fn curves(&self) -> impl Iterator<Item = &(Curve, Label)> {
        self.loops.iter().flatten()
    }

    /// With arcs of one circle, and lines in one line, that follow each other as one curve.
    pub fn joined(self) -> Profile {
        Profile { loops: self.loops.into_iter().map(|l| joined(l, true)).collect() }
    }

    /// The profile seen in other coordinates of its plane.
    pub fn mapped(&self, map: impl Fn(V2) -> V2 + Copy, mirrored: bool) -> Profile {
        let loops = self
            .loops
            .iter()
            .map(|l| {
                let out: Loop = l.iter().map(|(c, label)| (c.mapped(map, mirrored), label.clone())).collect();
                if mirrored { reversed(&out) } else { out }
            })
            .collect();
        Profile { loops }
    }
}

/// Where round surfaces are cut into facets.
///
/// Two solids that share a cylinder must approximate it with the same facets, or a boolean finds
/// slivers between them. So every circle about one line is divided at the same angles: a fixed
/// even division plus every angle some arc begins or ends at. An angle learned after the line was
/// already used makes the registry `stale`; the model is then built again with what it has learned.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    lines: Vec<Line>,
    pub stale: bool,
    /// Divisions of a full turn, if not the usual number.
    turn: Option<usize>,
}

#[derive(Clone, Debug)]
struct Line {
    /// The point of the line nearest the origin, and its direction with the sign settled.
    o: V3,
    d: V3,
    /// Tells apart the tube circles of a torus, which share no line in space.
    tag: [f64; 3],
    breaks: Vec<f64>,
}

crate::keep!(struct Registry { lines, stale, turn });
crate::keep!(struct Line { o, d, tag, breaks });

fn settled_direction(d: V3) -> V3 {
    let d = d.unit();
    let lead = [d.x, d.y, d.z].into_iter().find(|c| c.abs() > 1e-7).unwrap_or(1.0);
    if lead < 0.0 { -d } else { d }
}

fn wrap(a: f64) -> f64 {
    let a = a.rem_euclid(TAU);
    if a > TAU - 1e-10 { 0.0 } else { a }
}

impl Registry {
    /// One that divides every full turn into this many.
    pub fn dividing(turn: usize) -> Registry {
        Registry { turn: Some(turn.max(12)), ..Registry::default() }
    }

    /// How many lines it knows.
    pub fn count(&self) -> usize {
        self.lines.len()
    }

    /// What it was when it knew only so many. No line it had then has learned an angle since, or the
    /// registry would have become stale.
    pub fn first(&self, count: usize) -> Registry {
        Registry { lines: self.lines[..count.min(self.lines.len())].to_vec(), stale: false, turn: self.turn }
    }

    fn turn(&self) -> usize {
        self.turn.unwrap_or(TURN)
    }

    /// How far a round face turns from one facet to the next.
    pub(crate) fn step(&self) -> f64 {
        TAU / self.turn() as f64
    }

    /// The frame angles about a line are measured in: the same for everyone who names the line.
    pub fn frame(o: V3, d: V3) -> Frame {
        let d = settled_direction(d);
        Frame::from_normal(o - d * d.dot(o), d)
    }

    fn find(&self, o: V3, d: V3, tag: [f64; 3]) -> Option<usize> {
        let (frame, near) = (Self::frame(o, d), 1e-6);
        self.lines.iter().position(|l| {
            l.o.dist(frame.o) < near
                && l.d.dist(frame.z) < 1e-7
                && l.tag.iter().zip(tag).all(|(a, b)| (a - b).abs() < near)
        })
    }

    fn line(&mut self, o: V3, d: V3, tag: [f64; 3], ends: &[f64]) -> &[f64] {
        let (i, known) = match self.find(o, d, tag) {
            Some(i) => (i, true),
            None => {
                let frame = Self::frame(o, d);
                self.lines.push(Line { o: frame.o, d: frame.z, tag, breaks: Vec::new() });
                (self.lines.len() - 1, false)
            }
        };
        let step = TAU / self.turn() as f64;
        for &end in ends {
            let end = wrap(end);
            let line = &mut self.lines[i];
            let even = (end / step).round() * step;
            if (end - even).abs() < 1e-9 || line.breaks.iter().any(|b| (b - end).abs() < 1e-9) {
                continue;
            }
            line.breaks.push(end);
            self.stale |= known;
        }
        &self.lines[i].breaks
    }

    /// The angles that divide the turn from `start` by `sweep` about a line, both ends included,
    /// in the coordinates of [`Registry::frame`].
    pub(crate) fn divide(&mut self, o: V3, d: V3, tag: [f64; 3], start: f64, sweep: f64) -> Vec<f64> {
        let full = sweep.abs() > TAU - 1e-9;
        let ends = [start, start + sweep];
        let turn = self.turn();
        let step = TAU / turn as f64;
        let breaks = self.line(o, d, tag, if full { &[] } else { &ends });
        // An even division right next to a break would leave a sliver: the break replaces it.
        let mut stops: Vec<f64> = (0..turn)
            .map(|i| i as f64 * step)
            .filter(|a| {
                breaks.iter().all(|b| {
                    let gap = (a - b).rem_euclid(TAU);
                    gap.min(TAU - gap) > step * 0.05
                })
            })
            .chain(breaks.iter().copied())
            .collect();
        stops.sort_by(f64::total_cmp);
        if full {
            let mut out: Vec<f64> = if sweep > 0.0 { stops } else { stops.into_iter().rev().collect() };
            out.push(out[0] + TAU * sweep.signum());
            return out;
        }
        let mut out = vec![start];
        let mut inner: Vec<f64> = stops
            .into_iter()
            .map(|a| (a - start).rem_euclid(TAU))
            .map(|a| if sweep > 0.0 { a } else { a - TAU })
            .filter(|a| {
                let into = a / sweep;
                into > 0.0 && into < 1.0 && a.abs() > 1e-9 && (a - sweep).abs() > 1e-9
            })
            .collect();
        inner.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
        out.extend(inner.into_iter().map(|a| start + a));
        out.push(start + sweep);
        out
    }

    /// A curve of a profile lying in `plane`, as the parameters its points are at.
    pub(crate) fn stops(&mut self, plane: &Frame, curve: &Curve) -> Vec<f64> {
        match *curve {
            Curve::Line { .. } => vec![0.0, 1.0],
            Curve::Arc { c, r, start, sweep } => {
                let mut stops = self.divided(&Dial::flat(plane, c), start, sweep);
                // A blend beside the arc can begin a hair before its end, and points that near are one.
                let near = WELD / (r * sweep.abs());
                let end = stops.pop();
                stops.dedup_by(|next, t| *next - *t < near);
                while stops.len() > 1 && end.zip(stops.last()).is_some_and(|(end, t)| end - t < near) {
                    stops.pop();
                }
                stops.extend(end);
                stops
            }
        }
    }

    /// The same for a curve of a revolved profile, whose plane turns: circles are told apart by
    /// where they are along the axis.
    pub(crate) fn tube_stops(&mut self, axis: &Frame, curve: &Curve) -> Vec<f64> {
        match *curve {
            Curve::Line { .. } => vec![0.0, 1.0],
            Curve::Arc { c, r, start, sweep } => self.divided(&Dial::tube(axis, c, r), start, sweep),
        }
    }

    fn divided(&mut self, dial: &Dial, start: f64, sweep: f64) -> Vec<f64> {
        let stops = self.divide(dial.o, dial.d, dial.tag, dial.shift + dial.sign * start, dial.sign * sweep);
        stops.iter().map(|a| (dial.sign * (a - dial.shift) - start) / sweep).collect()
    }

    /// The parameters of an arc that sweeps several surfaces, each round a line of its own, so that
    /// all of them are divided alike. Each line learns the angles of the others. `extra` are angles
    /// there has to be a point at.
    pub(crate) fn agreed(&mut self, dials: &[Dial], start: f64, sweep: f64, extra: &[f64]) -> Vec<f64> {
        const SAME: f64 = 1e-7;
        let known: Vec<(usize, usize)> =
            dials.iter().filter_map(|d| self.find(d.o, d.d, d.tag)).map(|i| (i, self.lines[i].breaks.len())).collect();
        let (full, stale) = (sweep.abs() > TAU - 1e-9, self.stale);
        // How far round from the start, going the way of the arc.
        let round = |angle: f64| {
            let a = ((angle - start) * sweep.signum()).rem_euclid(TAU);
            if a > TAU - SAME && (full || sweep.abs() < TAU - 2.0 * SAME) { 0.0 } else { a }
        };
        let has = |list: &[f64], a: f64| list.iter().any(|b| (a - b).abs() < SAME);
        for dial in dials {
            let ends: Vec<f64> = extra.iter().map(|a| dial.shift + dial.sign * a).collect();
            self.line(dial.o, dial.d, dial.tag, &ends);
        }
        let mut all = Vec::new();
        for _ in 0..4 {
            let lists: Vec<Vec<f64>> = dials
                .iter()
                .map(|dial| {
                    let mut list: Vec<f64> = self.divided(dial, start, sweep).iter().map(|t| t * sweep.abs()).collect();
                    if full {
                        list.pop();
                        list.iter_mut().for_each(|a| *a = round(start + *a * sweep.signum()));
                        list.sort_by(f64::total_cmp);
                    }
                    list
                })
                .collect();
            all = lists[0].clone();
            if lists.iter().all(|l| l.len() == all.len() && l.iter().all(|a| has(&all, *a))) {
                break;
            }
            // First what has to be there, then the even divisions that leave no sliver.
            let mut wanted: Vec<f64> = if full { Vec::new() } else { vec![0.0, sweep.abs()] };
            for dial in dials {
                let breaks = self.line(dial.o, dial.d, dial.tag, &[]).to_vec();
                for a in breaks.iter().map(|b| round(dial.sign * (b - dial.shift))) {
                    if a < sweep.abs() && !has(&wanted, a) {
                        wanted.push(a);
                    }
                }
            }
            let room = TAU / self.turn() as f64 * 0.05;
            for a in lists.iter().flatten() {
                let gap = |b: &f64| if full { (a - b).abs().min(TAU - (a - b).abs()) } else { (a - b).abs() };
                if wanted.iter().all(|b| gap(b) > room) {
                    wanted.push(*a);
                }
            }
            for (dial, list) in dials.iter().zip(&lists) {
                let missing = wanted.iter().filter(|a| !has(list, **a));
                let angles: Vec<f64> =
                    missing.map(|a| wrap(dial.shift + dial.sign * (start + a * sweep.signum()))).collect();
                if let Some(i) = self.find(dial.o, dial.d, dial.tag) {
                    self.lines[i].breaks.extend(angles);
                }
            }
            wanted.sort_by(f64::total_cmp);
            all = wanted;
        }
        // A line that is new here has not been divided in any other way yet.
        self.stale = stale || known.iter().any(|(i, breaks)| self.lines[*i].breaks.len() > *breaks);
        if full {
            all.push(all[0] + TAU);
        }
        all.iter().map(|a| a / sweep.abs()).collect()
    }
}

/// How the angles of a circle in a profile's plane lie about the line it is divided round: there
/// each is `shift + sign * angle`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dial {
    o: V3,
    d: V3,
    tag: [f64; 3],
    shift: f64,
    sign: f64,
}

impl Dial {
    /// For a circle about `c` that is swept straight out of its plane.
    pub fn flat(plane: &Frame, c: V2) -> Dial {
        let centre = plane.at(c);
        let frame = Registry::frame(centre, plane.z);
        // The angle of a direction of the plane, in the line's own frame.
        let sign = plane.x.cross(plane.y).dot(frame.z).signum();
        let zero = frame.local_dir(plane.x);
        Dial { o: centre, d: plane.z, tag: [0.0; 3], shift: zero.y.atan2(zero.x), sign }
    }

    /// For a circle in the half plane of an axis it is swept round. Its angles go from the outward
    /// direction towards the settled axis direction.
    pub fn tube(axis: &Frame, c: V2, r: f64) -> Dial {
        let line = Registry::frame(axis.o, axis.z);
        let sign = line.z.dot(axis.z).signum();
        let height = line.z.dot(axis.o - line.o) + sign * c.y;
        Dial { o: axis.o, d: axis.z, tag: [1.0 + c.x, height, r], shift: 0.0, sign }
    }

    /// For angles that run the other way, from the one that is `zero` here.
    pub fn mirrored(self, zero: f64) -> Dial {
        Dial { shift: self.shift + self.sign * zero, sign: -self.sign, ..self }
    }
}

/// A profile's loops as points, and for each point the curve that leaves it.
pub(crate) fn outline(loops: &[Loop], mut stops: impl FnMut(&Curve) -> Vec<f64>) -> Vec<Vec<(V2, usize)>> {
    let mut index = 0;
    loops
        .iter()
        .map(|curves| {
            let mut out = Vec::new();
            for (curve, _) in curves {
                let ts = stops(curve);
                for &t in &ts[..ts.len() - 1] {
                    out.push((curve.at(t), index));
                }
                index += 1;
            }
            out
        })
        .collect()
}

pub(crate) fn check_profile(profile: &Profile) -> Result<()> {
    if profile.loops.is_empty() || profile.area() < WELD * WELD {
        return Err(KernelError::Impossible("The profile encloses no area.".into()));
    }
    for curves in &profile.loops {
        for (i, (curve, _)) in curves.iter().enumerate() {
            let next = &curves[(i + 1) % curves.len()].0;
            if curve.at(1.0).dist(next.at(0.0)) > 1e-5 {
                return Err(KernelError::Impossible("The profile is not closed.".into()));
            }
        }
    }
    Ok(())
}

/// Which way the edges run that sides have with the start.
#[derive(Clone, Debug)]
pub enum Ways {
    /// All by the ranks, and those round the holes of a taper and of a sweep not as in Fusion: as up to 0.1.4.
    Old,
    /// Those of these sides counter-clockwise round the start or not, whatever the ranks say. All others by them.
    Settled(Vec<(Label, bool)>),
}

impl Ways {
    /// All by the ranks.
    pub const RANKS: Ways = Ways::Settled(Vec::new());

    pub(crate) fn settled(&self) -> &[(Label, bool)] {
        if let Ways::Settled(sides) = self { sides } else { &[] }
    }
}

/// Labels for the two ends of an extrusion or a partial revolution.
#[derive(Clone, Debug)]
pub struct Ends {
    pub start: Label,
    pub end: Label,
    /// Their ranks, where the sides have 0.
    pub ranks: [i32; 2],
    pub ways: Ways,
    /// The way y points in the sketch the profile is from, which it does on an end in that plane too.
    pub up: V3,
}

impl Ends {
    /// Tells the sides which way their edges with the start run.
    pub(crate) fn note(&self, faces: &mut [Face]) {
        let Some(start) = faces.iter().find(|f| f.label == self.start) else { return };
        let Surface::Plane { o, .. } = start.surface else { return };
        let flat = Flat::through(o, start.normal(o));
        for (label, left) in self.ways.settled() {
            faces.iter_mut().filter(|f| f.label == *label).for_each(|f| f.settled = Some((flat, *left)));
        }
    }
}

/// Tells the sides of a sweep that comes back into the plane it began in where the edges at its two ends are. `rings`
/// has the points of the profile there.
pub(crate) fn note_back(faces: &mut [Face], outline: &[Vec<(V2, usize)>], rings: [&[V3]; 2]) {
    let Some((flat, _)) = faces.iter().find_map(|f| f.settled) else { return };
    if rings[1].iter().any(|p| flat.dist(*p).abs() > WELD) {
        return;
    }
    let mut base = 0;
    for points in outline {
        for i in 0..points.len() {
            let face = &mut faces[points[i].1];
            if face.settled.is_some() {
                let back = face.back.get_or_insert(Back { start: Vec::new(), end: Vec::new(), left: true });
                for (edge, ring) in [&mut back.start, &mut back.end].into_iter().zip(rings) {
                    edge.extend([ring[base + i], ring[base + (i + 1) % points.len()]]);
                }
            }
        }
        base += points.len();
    }
}

/// Ranks the faces of a sweep and tells its sides where they were swept to. The two ends, if it
/// has any, come last.
pub(crate) fn ranked(mut faces: Vec<Face>, sides: usize, ends: &Ends, run: V3) -> Vec<Face> {
    faces[..sides].iter_mut().for_each(|f| f.run = run);
    for (face, rank) in faces[sides..].iter_mut().zip(ends.ranks) {
        face.rank = rank;
    }
    ends.note(&mut faces);
    faces
}

/// The solid a profile in `plane` sweeps between two heights over it. `taper` leans the sides
/// outward by that angle (inward when negative), measured from the lower height.
pub fn prism(
    registry: &mut Registry,
    plane: &Frame,
    profile: &Profile,
    from: f64,
    to: f64,
    taper: f64,
    ends: &Ends,
) -> Result<Solid> {
    check_profile(profile)?;
    if (to - from).abs() < WELD {
        return Err(KernelError::Impossible("The extrusion has no height.".into()));
    }
    let (from, to) = (from.min(to), from.max(to));
    let base = Flat::through(plane.point(v3(0.0, 0.0, from)), plane.z);
    let top = Flat::through(plane.point(v3(0.0, 0.0, to)), plane.z);
    if taper.abs() > 1e-12 {
        return tapered(registry, plane, profile, (from, to), taper, ends);
    }
    swept(registry, plane, profile, &base, &top, ends)
}

/// The solid a profile sweeps along its plane's normal between two planes, which may be oblique.
pub fn swept(
    registry: &mut Registry,
    plane: &Frame,
    profile: &Profile,
    base: &Flat,
    top: &Flat,
    ends: &Ends,
) -> Result<Solid> {
    let outline = outline(&profile.loops, |c| registry.stops(plane, c));
    let reach = |flat: &Flat, p: V2| {
        let q = plane.at(p);
        q + plane.z * (-flat.dist(q) / flat.n.dot(plane.z))
    };
    let mut faces: Vec<Face> = profile.curves().map(|(curve, label)| side(plane, curve, label)).collect();
    if ends.up.dot(plane.y) < 0.0 {
        // Swept against the way it was drawn, nobody has looked at which end of an arc angles begin.
        let arcs = faces
            .iter_mut()
            .zip(profile.curves())
            .filter(|(_, (c, _))| matches!(c, Curve::Arc { .. }) && !c.is_circle());
        arcs.for_each(|(face, _)| face.up = V3::ZERO);
    }
    let caps = faces.len() as u32;
    for (flat, label, out) in [(base, &ends.start, -1.0), (top, &ends.end, 1.0)] {
        let n = flat.n * (out * flat.n.dot(plane.z).signum());
        let up = if flat.dist(plane.o).abs() < WELD { ends.up } else { V3::ZERO };
        faces.push(Face { up, ..Face::new(Surface::Plane { o: flat.n * flat.d, n }, false, label.clone()) });
    }
    let mut pool = Pool::default();
    let mut facets = Vec::new();
    let (mut low_loops, mut high_loops) = (Vec::new(), Vec::new());
    for points in &outline {
        let low: Vec<u32> = points.iter().map(|(p, _)| pool.add(reach(base, *p))).collect();
        let high: Vec<u32> = points.iter().map(|(p, _)| pool.add(reach(top, *p))).collect();
        for i in 0..points.len() {
            let j = (i + 1) % points.len();
            let along = plane.dir(v3(points[j].0.x - points[i].0.x, points[j].0.y - points[i].0.y, 0.0));
            let flat = Flat::through(plane.at(points[i].0), along.cross(plane.z));
            facets.push(Facet::new(flat, vec![vec![low[i], low[j], high[j], high[i]]], points[i].1 as u32));
        }
        low_loops.push(low.into_iter().rev().collect());
        high_loops.push(high);
    }
    let cap = |flat: &Flat, out: f64| if flat.n.dot(plane.z) * out > 0.0 { *flat } else { flat.flipped() };
    facets.push(Facet::new(cap(base, -1.0), low_loops, caps));
    facets.push(Facet::new(cap(top, 1.0), high_loops, caps + 1));
    let faces = ranked(faces, caps as usize, ends, plane.z);
    let solid = Solid { points: pool.points, facets, faces, open: None };
    solid.check()?;
    Ok(solid)
}

/// The face a curve sweeps along the plane's normal. Loops keep the material on their left, so an
/// arc turning left is an outside surface and one turning right a hole.
pub(crate) fn side(plane: &Frame, curve: &Curve, label: &Label) -> Face {
    let (surface, flip, up) = match *curve {
        Curve::Line { a, b } => {
            let d = (b - a).unit();
            (Surface::Plane { o: plane.at(a), n: plane.dir(v3(d.y, -d.x, 0.0)) }, false, plane.z)
        }
        Curve::Arc { c, r, start, sweep } => {
            // Angles count from the plane's x, or from the end that an arc turns left from.
            let zero = if curve.is_circle() { 0.0 } else { start.min(start + sweep) };
            let zero = plane.dir(v3(zero.cos(), zero.sin(), 0.0));
            (Surface::Cylinder { o: plane.at(c), axis: plane.z, r }, sweep < 0.0, zero)
        }
    };
    Face { up, ..Face::new(surface, flip, label.clone()) }
}

/// The same where it leans to the right of the curve by an angle as it rises from a height.
pub(crate) fn leaning(plane: &Frame, curve: &Curve, label: &Label, from: f64, taper: f64) -> Face {
    let (surface, flip) = match *curve {
        Curve::Line { a, b } => {
            let d = (b - a).unit();
            let n = plane.dir(v3(d.y, -d.x, -taper.tan())).unit();
            (Surface::Plane { o: plane.at(a) + plane.z * from, n }, false)
        }
        Curve::Arc { c, r, sweep, .. } => {
            // The radius grows with height by the taper, or shrinks for a hole's wall.
            let slope = taper.tan() * sweep.signum();
            let apex = plane.at(c) + plane.z * (from - r / slope);
            let axis = if slope > 0.0 { plane.z } else { -plane.z };
            (Surface::Cone { o: apex, axis, half: slope.abs().atan() }, sweep < 0.0)
        }
    };
    Face { up: plane.z, ..Face::new(surface, flip, label.clone()) }
}

fn tapered(
    registry: &mut Registry,
    plane: &Frame,
    profile: &Profile,
    (from, to): (f64, f64),
    taper: f64,
    ends: &Ends,
) -> Result<Solid> {
    let height = to - from;
    let grow = height * taper.tan();
    let mut far = Vec::new();
    for curves in &profile.loops {
        far.push(offset_loop(curves, grow, true)?);
    }
    let near_outline = outline(&profile.loops, |c| registry.stops(plane, c));
    // The far end's points: the same fractions of the matching far curve.
    let mut shifted = Vec::new();
    for (curves, moved) in profile.loops.iter().zip(&far) {
        let mut points = Vec::new();
        for ((curve, _), (other, _)) in curves.iter().zip(moved) {
            let ts = registry.stops(plane, curve);
            points.extend(ts[..ts.len() - 1].iter().map(|&t| other.at(t)));
        }
        shifted.push(points);
    }
    let faces: Vec<Face> = profile
        .curves()
        .map(|(curve, label)| leaning(plane, curve, label, from, taper))
        .chain([(from, -plane.z, &ends.start), (to, plane.z, &ends.end)].map(|(height, n, label)| {
            let up = if height.abs() < WELD { ends.up } else { V3::ZERO };
            Face { up, ..Face::new(Surface::Plane { o: plane.o + plane.z * height, n }, false, label.clone()) }
        }))
        .collect();
    let caps = faces.len() as u32 - 2;
    let mut pool = Pool::default();
    let mut facets = Vec::new();
    let (mut low_loops, mut high_loops) = (Vec::new(), Vec::new());
    for (points, other) in near_outline.iter().zip(&shifted) {
        let low: Vec<u32> = points.iter().map(|(p, _)| pool.add(plane.at(*p) + plane.z * from)).collect();
        let high: Vec<u32> = other.iter().map(|p| pool.add(plane.at(*p) + plane.z * to)).collect();
        for i in 0..points.len() {
            let j = (i + 1) % points.len();
            push_facet(&mut facets, &pool, vec![low[i], low[j], high[j], high[i]], points[i].1 as u32);
        }
        low_loops.push(low.into_iter().rev().collect());
        high_loops.push(high);
    }
    facets.push(Facet::new(Flat::through(plane.point(v3(0.0, 0.0, from)), -plane.z), low_loops, caps));
    facets.push(Facet::new(Flat::through(plane.point(v3(0.0, 0.0, to)), plane.z), high_loops, caps + 1));
    let mut faces = ranked(faces, caps as usize, ends, plane.z);
    if let Ways::Settled(_) = ends.ways {
        // Fusion makes a hole as if it took a body of its own away.
        let outside = profile.loops.first().map_or(0, Vec::len);
        faces[outside..caps as usize].iter_mut().for_each(|f| (f.rank, f.settled) = (2 * ends.ranks[0], None));
    }
    let solid = Solid { points: pool.points, facets, faces, open: None };
    solid.check()?;
    Ok(solid)
}

/// Curves moved `d` to their right, which is away from the material of a loop, with corners kept sharp. The ends of a
/// chain that does not close stay square to where they were.
pub(crate) fn offset_loop(curves: &Loop, d: f64, closed: bool) -> Result<Loop> {
    let fold = || KernelError::Impossible("The taper is too steep: the profile closes up before the end.".to_owned());
    let mut moved = Vec::new();
    for (curve, label) in curves {
        moved.push((
            match *curve {
                Curve::Line { a, b } => {
                    let out = -(b - a).unit().left() * d;
                    Curve::Line { a: a + out, b: b + out }
                }
                Curve::Arc { c, r, start, sweep } => {
                    let r = r + d * sweep.signum();
                    if r < WELD {
                        return Err(fold());
                    }
                    Curve::Arc { c, r, start, sweep }
                }
            },
            label.clone(),
        ));
    }
    let n = moved.len();
    if n == 1 {
        return Ok(moved);
    }
    let corners: Vec<V2> = (0..n)
        .map(|i| {
            let (before, after) = (&moved[(i + n - 1) % n].0, &moved[i].0);
            if i == 0 && !closed {
                return Ok(after.at(0.0));
            }
            match (before, after) {
                (Curve::Line { a, b }, Curve::Line { a: c, b: e }) => {
                    let (p, q) = (*b - *a, *e - *c);
                    let det = p.cross(q);
                    if det.abs() < 1e-9 * p.len() * q.len() {
                        return Ok(*c);
                    }
                    Ok(*a + p * ((*c - *a).cross(q) / det))
                }
                // An arc keeps its angles only where it runs smoothly into its neighbour.
                _ if before.at(1.0).dist(after.at(0.0)) < 1e-6 => Ok(after.at(0.0)),
                _ => Err(KernelError::Unsupported(
                    "Tapering a profile where an arc meets another curve at a corner".into(),
                )),
            }
        })
        .collect::<Result<_>>()?;
    for i in 0..n {
        if let Curve::Line { a, b } = &mut moved[i].0 {
            let before = *b - *a;
            let end = if i + 1 == n && !closed { *b } else { corners[(i + 1) % n] };
            (*a, *b) = (corners[i], end);
            if (*b - *a).dot(before) <= 0.0 {
                return Err(fold());
            }
        }
    }
    Ok(moved)
}

/// Adds a facet, as triangles when its corners are not in one plane.
pub fn push_facet(facets: &mut Vec<Facet>, pool: &Pool, mut points: Vec<u32>, face: u32) {
    points.dedup();
    while points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    if points.len() < 3 {
        return;
    }
    let at = |i: usize| pool.points[points[i] as usize];
    let mut n = V3::ZERO;
    for i in 1..points.len() - 1 {
        n += (at(i) - at(0)).cross(at(i + 1) - at(0));
    }
    let flat = Flat::through(at(0), n);
    if (0..points.len()).all(|i| flat.dist(at(i)).abs() < 1e-9) {
        facets.push(Facet::new(flat, vec![points], face));
        return;
    }
    for i in 1..points.len() - 1 {
        let n = (at(i) - at(0)).cross(at(i + 1) - at(0));
        facets.push(Facet::new(Flat::through(at(0), n), vec![vec![points[0], points[i], points[i + 1]]], face));
    }
}

/// Whether curves in the half plane of an axis reach over it.
pub(crate) fn crosses_axis<'a>(curves: impl Iterator<Item = &'a Curve>) -> bool {
    let low = curves.map(|c| match *c {
        Curve::Line { a, b } => a.x.min(b.x),
        Curve::Arc { c: centre, r, .. } => {
            let steps = (0..=64).map(|i| c.at(f64::from(i) / 64.0).x).fold(f64::MAX, f64::min);
            if centre.x - r >= -WELD { centre.x - r } else { steps }
        }
    });
    low.fold(f64::MAX, f64::min) < -1e-5
}

/// The solid a profile sweeps round an axis. The profile is in the axis's half plane: `x` is the
/// distance from the axis and `y` the height along `axis.z`. The turn begins at `axis.x`.
pub fn revolve(
    registry: &mut Registry,
    axis: &Frame,
    profile: &Profile,
    start: f64,
    sweep: f64,
    ends: &Ends,
) -> Result<Solid> {
    check_profile(profile)?;
    if sweep.abs() < 1e-9 {
        return Err(KernelError::Impossible("The revolution has no angle.".into()));
    }
    if crosses_axis(profile.curves().map(|(c, _)| c)) {
        return Err(KernelError::Impossible("The profile crosses the axis it turns about.".into()));
    }
    let turning = axis.z * sweep.signum();
    let (start, sweep, first, last) = if sweep < 0.0 {
        (start + sweep, -sweep, &ends.end, &ends.start)
    } else {
        (start, sweep, &ends.start, &ends.end)
    };
    let full = sweep > TAU - 1e-9;
    let outline = outline(&profile.loops, |c| registry.tube_stops(axis, c));

    let frame = Registry::frame(axis.o, axis.z);
    let sign = frame.z.dot(axis.z).signum();
    let zero = frame.local_dir(axis.x);
    let shift = zero.y.atan2(zero.x);
    let angles: Vec<f64> = registry
        .divide(axis.o, axis.z, [0.0; 3], shift + sign * start, sign * if full { TAU } else { sweep })
        .iter()
        .map(|a| sign * (a - shift))
        .collect();

    let mut faces: Vec<Face> = Vec::new();
    for (curve, label) in profile.curves() {
        faces.push(turned(axis, curve, label));
    }
    let mut pool = Pool::default();
    let place = |p: V2, angle: f64| {
        let r = if p.x.abs() < WELD { 0.0 } else { p.x };
        let (s, c) = angle.sin_cos();
        axis.point(v3(r * c, r * s, p.y))
    };
    let steps = angles.len() - 1;
    let mut facets = Vec::new();
    // Rings of points, one per angle; the last ring is the first again on a full turn.
    let rings: Vec<Vec<Vec<u32>>> = (0..=steps)
        .map(|k| {
            let angle = if full && k == steps { angles[0] } else { angles[k] };
            outline.iter().map(|points| points.iter().map(|(p, _)| pool.add(place(*p, angle))).collect()).collect()
        })
        .collect();
    for k in 0..steps {
        for (l, points) in outline.iter().enumerate() {
            for i in 0..points.len() {
                let j = (i + 1) % points.len();
                let (here, there) = (&rings[k][l], &rings[k + 1][l]);
                push_facet(&mut facets, &pool, vec![here[i], there[i], there[j], here[j]], points[i].1 as u32);
            }
        }
    }
    if !full {
        let caps = [(0, start, first, -1.0), (steps, start + sweep, last, 1.0)];
        for (k, at, label, out) in caps {
            let (ring, angle) = (&rings[k], angles[k]);
            let (s, c) = angle.sin_cos();
            let n = axis.dir(v3(-s, c, 0.0)) * out;
            let loops =
                ring.iter().map(|l| if out < 0.0 { l.clone() } else { l.iter().rev().copied().collect() }).collect();
            let face = faces.len() as u32;
            let up = if at.abs() < 1e-9 { ends.up } else { V3::ZERO };
            faces.push(Face { up, ..Face::new(Surface::Plane { o: axis.o, n }, false, label.clone()) });
            facets.push(Facet::new(Flat::through(axis.o, n), loops, face));
        }
    }
    let sides = profile.curves().count();
    // The caps in the order of the ends, whichever way it turned.
    let ends = Ends {
        ranks: if turning.dot(axis.z) < 0.0 { [ends.ranks[1], ends.ranks[0]] } else { ends.ranks },
        ..ends.clone()
    };
    let mut faces = ranked(faces, sides, &ends, turning);
    if !full {
        let ring = |k: usize| -> Vec<V3> { rings[k].iter().flatten().map(|&v| pool.points[v as usize]).collect() };
        let (low, high) = (ring(0), ring(steps));
        note_back(&mut faces, &outline, if turning.dot(axis.z) < 0.0 { [&high, &low] } else { [&low, &high] });
    }
    let solid = Solid { points: pool.points, facets, faces, open: None }.dissolve();
    solid.check()?;
    Ok(solid)
}

/// The face a curve of a half-plane profile sweeps round the axis.
pub(crate) fn turned(axis: &Frame, curve: &Curve, label: &Label) -> Face {
    let on_axis = |z: f64| axis.o + axis.z * z;
    let (surface, flip) = match *curve {
        Curve::Line { a, b } => {
            let d = (b - a).unit();
            let out = v2(d.y, -d.x); // away from the material
            if d.x.abs() < 1e-9 {
                (Surface::Cylinder { o: axis.o, axis: axis.z, r: a.x }, out.x < 0.0)
            } else if d.y.abs() < 1e-9 {
                (Surface::Plane { o: on_axis(a.y), n: axis.z * out.y.signum() }, false)
            } else {
                let apex = a.y - a.x * d.y / d.x;
                let opens = if d.x * d.y > 0.0 { axis.z } else { -axis.z };
                let half = (d.x / d.y).abs().atan();
                (Surface::Cone { o: on_axis(apex), axis: opens, half }, out.x < 0.0)
            }
        }
        Curve::Arc { c, r, sweep, .. } => {
            let surface = if c.x.abs() < WELD {
                Surface::Sphere { o: on_axis(c.y), r }
            } else {
                Surface::Torus { o: on_axis(c.y), axis: axis.z, major: c.x, minor: r }
            };
            (surface, sweep < 0.0)
        }
    };
    // Those of what is turned count from where the profile is.
    let up = if let Surface::Cylinder { .. } = surface { axis.x } else { V3::ZERO };
    Face { up, ..Face::new(surface, flip, label.clone()) }
}

/// A patch of a sphere between arcs that meet end to end, facing out of the sphere. `border` runs
/// counter-clockwise seen from outside.
pub fn sphere_patch(facets: &mut Vec<Facet>, pool: &mut Pool, o: V3, r: f64, border: &[u32], face: u32, turned: bool) {
    let dirs: Vec<V3> = border.iter().map(|&v| (pool.points[v as usize] - o) * (1.0 / r)).collect();
    let middle = dirs.iter().fold(V3::ZERO, |s, d| s + *d).unit();
    const RINGS: usize = 6;
    let mut rings: Vec<Vec<u32>> = vec![vec![pool.add(o + middle * r)]];
    for k in 1..RINGS {
        let t = k as f64 / RINGS as f64;
        rings.push(
            dirs.iter()
                .map(|d| {
                    let angle = middle.dot(*d).clamp(-1.0, 1.0).acos();
                    let p = if angle < 1e-12 {
                        middle
                    } else {
                        (middle * ((1.0 - t) * angle).sin() + *d * (t * angle).sin()) * (1.0 / angle.sin())
                    };
                    pool.add(o + p * r)
                })
                .collect(),
        );
    }
    rings.push(border.to_vec());
    let n = border.len();
    let mut push = |mut t: Vec<u32>| {
        if turned {
            t.reverse();
        }
        push_facet(facets, pool, t, face);
    };
    for i in 0..n {
        let j = (i + 1) % n;
        push(vec![rings[0][0], rings[1][i], rings[1][j]]);
        for k in 1..RINGS {
            push(vec![rings[k][i], rings[k + 1][i], rings[k + 1][j]]);
            push(vec![rings[k][i], rings[k + 1][j], rings[k][j]]);
        }
    }
}

/// The points of an arc in `plane`, divided as every circle about its line is.
pub fn arc_points(registry: &mut Registry, plane: &Frame, curve: &Curve) -> Vec<V3> {
    registry.stops(plane, curve).iter().map(|&t| plane.at(curve.at(t))).collect()
}

/// Whether loops of curves enclose a point.
pub fn profile_contains(profile: &Profile, p: V2) -> bool {
    let shapes: Vec<Vec<V2>> = profile
        .loops
        .iter()
        .map(|l| {
            l.iter()
                .flat_map(|(c, _)| {
                    let n = if matches!(c, Curve::Line { .. }) { 1 } else { 96 };
                    (0..n).map(move |i| c.at(f64::from(i) / f64::from(n)))
                })
                .collect()
        })
        .collect();
    arrange::inside(p, shapes.iter().map(Vec::as_slice))
}

/// The direction a curve sets off in and arrives in.
pub fn tangents(curve: &Curve) -> (V2, V2) {
    match *curve {
        Curve::Line { a, b } => ((b - a).unit(), (b - a).unit()),
        Curve::Arc { start, sweep, .. } => {
            let turn = |a: f64| v2(a.cos(), a.sin()).left() * sweep.signum();
            (turn(start), turn(start + sweep))
        }
    }
}
