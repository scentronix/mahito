//! Sweeps a profile along a path of lines and arcs.
//!
//! The path says exactly where one piece of the sweep ends and the next begins. The points there
//! are worked out once and used by both, so the whole is one solid with nothing to unite.

use std::f64::consts::{PI, TAU};

use crate::boolean::{Op, combine};
use crate::build::{Curve, Dial, Ends, Profile, Registry, Ways, check_profile, crosses_axis, outline, push_facet};
use crate::build::{note_back, side, turned};
use crate::curves::Stretch;
use crate::freeform::FreeForm;
use crate::helical::Helical;
use crate::math::{Frame, V2, V3, WELD, v2, v3};
use crate::nurbs::NurbsCurve;
use crate::sew::{Cap, Patch, sew_halved};
use crate::solid::{Bounds, Face, Facet, KernelError, Label, Pool, Result, Solid};
use crate::surface::{Flat, Surface};

/// Directions that differ less than this are the same.
const SMOOTH: f64 = 1e-6;

/// How a plane cuts a piece of a path.
#[derive(Clone, Copy, PartialEq)]
enum Cut {
    Square,
    Slant,
    /// The piece lies in the plane.
    Along,
}

/// One curve of a path. An arc turns from `a` by the right hand about `z`, by a `sweep` above zero.
#[derive(Clone, Copy, Debug)]
pub enum Leg {
    Line { a: V3, b: V3 },
    Arc { c: V3, z: V3, a: V3, sweep: f64 },
}

impl Leg {
    fn full(&self) -> bool {
        matches!(self, Leg::Arc { sweep, .. } if *sweep > TAU - 1e-9)
    }

    pub fn len(&self) -> f64 {
        match *self {
            Leg::Line { a, b } => a.dist(b),
            Leg::Arc { c, a, sweep, .. } => a.dist(c) * sweep,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() < WELD
    }

    /// The point at a fraction of the piece.
    pub(crate) fn at(&self, t: f64) -> V3 {
        match *self {
            Leg::Line { a, b } => a.lerp(b, t),
            Leg::Arc { c, z, a, sweep } => Frame::rotation(c, z, sweep * t).point(a),
        }
    }

    /// Where it begins and where it ends.
    pub fn ends(&self) -> [V3; 2] {
        [self.at(0.0), self.at(1.0)]
    }

    pub(crate) fn heading(&self, t: f64) -> V3 {
        match *self {
            Leg::Line { a, b } => (b - a).unit(),
            Leg::Arc { c, z, .. } => z.cross(self.at(t) - c).unit(),
        }
    }

    pub fn reversed(&self) -> Leg {
        match *self {
            Leg::Line { a, b } => Leg::Line { a: b, b: a },
            Leg::Arc { c, z, sweep, .. } => Leg::Arc { c, z: -z, a: self.at(1.0), sweep },
        }
    }

    /// This and the next piece as one, if they are on one line or circle and go the same way.
    fn with(&self, next: &Leg) -> Option<Leg> {
        match (*self, *next) {
            (Leg::Line { a, b }, Leg::Line { b: to, .. }) => {
                let d = (to - a).unit();
                let straight = self.heading(0.0).cross(next.heading(0.0)).len() < SMOOTH;
                let on = (b - a - d * d.dot(b - a)).len() < WELD && d.dot(b - a) > 0.0 && d.dot(to - b) > 0.0;
                (straight && on).then_some(Leg::Line { a, b: to })
            }
            (Leg::Arc { c, z, a, sweep }, Leg::Arc { c: c2, z: z2, a: a2, sweep: more }) => {
                let round = c.dist(c2) < WELD && z.dist(z2) < SMOOTH && (a.dist(c) - a2.dist(c2)).abs() < WELD;
                (round && sweep + more < TAU + SMOOTH).then_some(Leg::Arc { c, z, a, sweep: sweep + more })
            }
            _ => None,
        }
    }

    fn part(&self, from: f64, to: f64) -> Leg {
        match *self {
            Leg::Line { .. } => Leg::Line { a: self.at(from), b: self.at(to) },
            Leg::Arc { c, z, sweep, .. } => Leg::Arc { c, z, a: self.at(from), sweep: sweep * (to - from) },
        }
    }

    pub fn moved(&self, by: &Frame) -> Leg {
        match *self {
            Leg::Line { a, b } => Leg::Line { a: by.point(a), b: by.point(b) },
            Leg::Arc { c, z, a, sweep } => {
                let z = if by.is_mirrored() { -by.dir(z) } else { by.dir(z) };
                Leg::Arc { c: by.point(c), z, a: by.point(a), sweep }
            }
        }
    }

    /// With its ends at these points, which are near to where they are.
    fn between(&self, from: V3, to: V3) -> Leg {
        match *self {
            Leg::Line { .. } => Leg::Line { a: from, b: to },
            Leg::Arc { c, z, a, sweep } => {
                let on = |p: V3| (p - c - z * z.dot(p - c)).unit();
                let turn = |p: V3, q: V3| z.dot(on(p).cross(on(q))).atan2(on(p).dot(on(q)));
                let sweep = sweep - turn(a, from) + turn(self.at(1.0), to);
                Leg::Arc { c, z, a: c + on(from) * a.dist(c), sweep }
            }
        }
    }

    /// Where a plane cuts it, as fractions of the piece, and how. Of a piece that lies in the plane it
    /// is where that is nearest to `near`.
    fn crossings(&self, plane: &Frame, near: V3) -> (Vec<f64>, Cut) {
        let height = |p: V3| plane.z.dot(p - plane.o);
        match *self {
            Leg::Line { a, b } => {
                let (from, to) = (height(a), height(b));
                let how = if self.heading(0.0).cross(plane.z).len() < SMOOTH { Cut::Square } else { Cut::Slant };
                if (from - to).abs() < WELD {
                    let nearest = ((near - a).dot(b - a) / (b - a).dot(b - a)).clamp(0.0, 1.0);
                    return (if from.abs() < WELD { vec![nearest] } else { vec![] }, Cut::Along);
                }
                // At a slant the height says less of how far along it is.
                let slack = WELD / (from - to).abs();
                let t = from / (from - to);
                ((-slack..=1.0 + slack).contains(&t).then_some(t.clamp(0.0, 1.0)).into_iter().collect(), how)
            }
            Leg::Arc { c, z, a, sweep } => {
                let r = a.dist(c);
                if z.dot(plane.z).abs() < SMOOTH && height(c).abs() < WELD * r.max(1.0) {
                    let (x, out) = ((a - c).unit(), plane.z.cross(z).unit());
                    let slack = WELD / r;
                    let found = [out, -out].into_iter().filter_map(|w| {
                        let turn = z.cross(x).dot(w).atan2(x.dot(w)).rem_euclid(TAU);
                        let turn = if turn > TAU - slack { 0.0 } else { turn };
                        (turn <= sweep + slack).then_some((turn / sweep).min(1.0))
                    });
                    return (found.collect(), Cut::Square);
                }
                // How high it is goes up and down once round the circle.
                let turned = |v: V3| {
                    let x = (a - c).unit();
                    (z.cross(x).dot(v).atan2(x.dot(v)).rem_euclid(TAU) / sweep).min(1.0)
                };
                let up = plane.z - z * z.dot(plane.z);
                let (middle, most) = (height(c), up.len() * r);
                let found = if most < WELD {
                    if middle.abs() > WELD { vec![] } else { vec![turned(near - c), 0.0, 1.0] }
                } else if middle.abs() > most + WELD {
                    vec![]
                } else {
                    let half = (-middle / most).clamp(-1.0, 1.0).acos();
                    let aside = z.cross(up.unit());
                    vec![half, -half].into_iter().map(|t| turned(up.unit() * t.cos() + aside * t.sin())).collect()
                };
                // One that is not on the arc has become its end.
                let on = |&t: &f64| most < WELD || height(self.at(t)).abs() < 2.0 * WELD;
                (found.into_iter().filter(on).collect(), if most < WELD { Cut::Along } else { Cut::Slant })
            }
        }
    }
}

/// Curves that follow on each other, each with the name it has in the labels of side faces.
#[derive(Clone, Debug)]
pub struct Path {
    pub(crate) pieces: Vec<(Leg, Label)>,
    pub closed: bool,
}

fn slanted() -> KernelError {
    KernelError::Unsupported("A sweep of a profile that is not perpendicular to its path".into())
}

impl Path {
    /// From curves in any order and direction.
    pub fn new(mut curves: Vec<(Leg, Label)>) -> Result<Path> {
        if curves.is_empty() || curves.iter().any(|(p, _)| p.is_empty()) {
            return Err(KernelError::Impossible("The path has no length.".into()));
        }
        if curves.iter().any(|(p, _)| p.full()) {
            if curves.len() > 1 {
                return Err(KernelError::Impossible("A circle cannot be part of a longer path.".into()));
            }
            return Ok(Path { pieces: curves, closed: true });
        }
        let ends: Vec<V3> = curves.iter().flat_map(|(p, _)| [p.at(0.0), p.at(1.0)]).collect();
        let partners = |i: usize| (0..ends.len()).filter(move |&j| j / 2 != i / 2).collect::<Vec<_>>();
        let mut next = vec![None; ends.len()];
        for i in 0..ends.len() {
            let mut near = partners(i).into_iter().filter(|&j| ends[i].dist(ends[j]) < WELD);
            next[i] = near.next();
            if near.next().is_some() {
                return Err(KernelError::Impossible("The path branches: more than two of its curves meet.".into()));
            }
        }
        let closed = next.iter().all(Option::is_some);
        let mut at = next.iter().position(Option::is_none).unwrap_or(0);
        let mut order: Vec<usize> = Vec::new();
        loop {
            order.push(at);
            // Over the curve to its other end, and on to the curve that follows.
            match next[at ^ 1] {
                Some(j) if order.len() < curves.len() && j != order[0] => at = j,
                _ => break,
            }
        }
        if order.len() < curves.len() {
            return Err(KernelError::Impossible("The curves of the path are not connected.".into()));
        }
        curves = order
            .into_iter()
            .map(|i| {
                let (piece, label) = &curves[i / 2];
                (if i % 2 == 0 { *piece } else { piece.reversed() }, label.clone())
            })
            .collect();
        let mut path = Path { pieces: curves, closed };
        path.join();
        path.simplify();
        Ok(path)
    }

    /// The pieces that follow on each other, by number.
    fn joints(&self) -> impl Iterator<Item = (usize, usize)> + use<> {
        let (n, round) = (self.pieces.len(), self.closed && self.pieces.len() > 1);
        (0..n).map(move |i| (i, (i + 1) % n)).filter(move |(_, j)| *j > 0 || round)
    }

    /// Puts the joints where the curves themselves say they are. One that would move by more than two
    /// points of one place are apart is a corner.
    fn join(&mut self) {
        let mut ends: Vec<[V3; 2]> = self.pieces.iter().map(|(p, _)| [p.at(0.0), p.at(1.0)]).collect();
        for (i, j) in self.joints() {
            let near = ends[i][1];
            let at = meeting(&self.pieces[i].0, &self.pieces[j].0, near).filter(|p| p.dist(near) < WELD);
            (ends[i][1], ends[j][0]) = (at.unwrap_or(near), at.unwrap_or(near));
        }
        for ((piece, _), [from, to]) in self.pieces.iter_mut().zip(ends) {
            *piece = piece.between(from, to);
        }
    }

    /// Makes one piece of those that go on along the same line or round the same circle.
    fn simplify(&mut self) {
        let mut out: Vec<(Leg, Label)> = Vec::new();
        for (piece, label) in self.pieces.drain(..) {
            match out.last_mut() {
                Some((last, _)) if let Some(both) = last.with(&piece) => *last = both,
                _ => out.push((piece, label)),
            }
        }
        // Round a closed path the last piece can go on in the first.
        if self.closed
            && let [(first, _), .., (last, _)] = &mut out[..]
            && let Some(both) = last.with(first)
        {
            *first = both;
            out.pop();
        }
        if let ([(Leg::Arc { sweep, .. }, _)], true) = (&mut out[..], self.closed) {
            *sweep = TAU;
        }
        self.pieces = out;
    }

    pub fn len(&self) -> f64 {
        self.pieces.iter().map(|(p, _)| p.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// Whether it is one straight line.
    pub fn is_straight(&self) -> bool {
        matches!(self.pieces[..], [(Leg::Line { .. }, _)])
    }

    /// Whether the holes of a profile that sets off along its plane's normal have their edges run as those of an
    /// extrusion. If not, Fusion has them run the way the edge round the outside does.
    pub fn is_simple(&self, profile: &Profile) -> bool {
        let square =
            |(i, j): (usize, usize)| self.pieces[i].0.heading(1.0).dot(self.pieces[j].0.heading(0.0)).abs() < SMOOTH;
        let straight = self.pieces.iter().all(|(p, _)| matches!(p, Leg::Line { .. }));
        let angular = profile.curves().all(|(c, _)| matches!(c.plain(), Some(Curve::Line { .. })));
        self.pieces.len() == 1 || straight && (angular || self.joints().all(square))
    }

    /// The direction it begins in.
    pub fn sets_off(&self) -> V3 {
        self.pieces[0].0.heading(0.0)
    }

    pub fn moved(&self, by: &Frame, name: impl Fn(&Label) -> Label) -> Path {
        Path { pieces: self.pieces.iter().map(|(p, l)| (p.moved(by), name(l))).collect(), ..*self }
    }

    fn reversed(&self) -> Path {
        Path { pieces: self.pieces.iter().rev().map(|(p, l)| (p.reversed(), l.clone())).collect(), ..*self }
    }

    /// Brings the path to the plane of a profile: how far along the path the profile is, and the
    /// path, going away from the profile, or along the plane's normal where the profile is in the
    /// middle. A path can also begin past the plane.
    pub fn from_profile(&self, plane: &Frame, near: V3) -> Result<(Path, f64)> {
        let (mut best, mut run, mut slant, mut beside) = (None::<(f64, f64, bool)>, 0.0, f64::MAX, f64::MAX);
        for (piece, _) in &self.pieces {
            let (found, how) = piece.crossings(plane, near);
            for t in found {
                let far = piece.at(t).dist(near);
                if how == Cut::Slant {
                    slant = slant.min(far);
                } else if how == Cut::Along {
                    beside = beside.min(far);
                } else if best.is_none_or(|(least, ..)| far < least - WELD) {
                    best = Some((far, run + t * piece.len(), piece.heading(t).dot(plane.z) > 0.0));
                }
            }
            run += piece.len();
        }
        // Fusion starts where the path is nearest, also at a slant. A piece in the plane itself stops it
        // if that is as near, but round a closed path it is never minded.
        if best.is_some_and(|(far, ..)| slant < far - WELD || (!self.closed && beside < far + WELD)) {
            return Err(slanted());
        }
        if let Some((_, at, along)) = best {
            let back = if self.closed || (at > WELD && at < run - WELD) { !along } else { at > WELD };
            return Ok(if back { (self.reversed(), run - at) } else { (self.clone(), at) });
        }
        if slant.min(beside) < f64::MAX || self.closed {
            return Err(slanted());
        }
        let behind = |path: Path| {
            let first = &path.pieces[0].0;
            let (z, off) = (first.heading(0.0), plane.o - first.at(0.0));
            (z.cross(plane.z).len() < SMOOTH && z.dot(off) < 0.0).then(|| (-z.dot(off), path))
        };
        let near = [self.clone(), self.reversed()].into_iter().filter_map(behind).min_by(|a, b| a.0.total_cmp(&b.0));
        let (off, path) = near.ok_or_else(slanted)?;
        match path.pieces[0].0 {
            Leg::Arc { c, a, .. } if off >= a.dist(c) => {
                Err(KernelError::Unsupported("A sweep along an arc whose circle does not reach the profile".into()))
            }
            _ => Ok((path, 0.0)),
        }
    }

    /// The part between two distances along it. In a closed path it can go over the start.
    pub fn part(&self, from: f64, to: f64) -> Path {
        let len = self.len();
        if let [(piece, label)] = &self.pieces[..]
            && piece.full()
        {
            return Path { pieces: vec![(piece.part(from / len, to / len), label.clone())], closed: false };
        }
        let (from, to) =
            if self.closed { (from.rem_euclid(len), to - from + from.rem_euclid(len)) } else { (from, to) };
        let rounds = if self.closed { 2 } else { 1 };
        let mut run = 0.0;
        let mut pieces = Vec::new();
        for (piece, label) in self.pieces.iter().cycle().take(rounds * self.pieces.len()) {
            let len = piece.len();
            let (a, b) = (((from - run) / len).max(0.0), ((to - run) / len).min(1.0));
            if (b - a) * len > WELD {
                pieces.push((piece.part(a, b), label.clone()));
            }
            run += len;
        }
        Path { pieces, closed: false }
    }
}

/// Where two curves run into each other smoothly, if they do. That is known exactly from the
/// curves, while their ends can be a little off.
fn meeting(one: &Leg, two: &Leg, near: V3) -> Option<V3> {
    const SAME: f64 = 1e-8;
    let flat = |p: V3, c: V3, z: V3| z.dot(p - c).abs() < WELD;
    match (*one, *two) {
        (Leg::Line { .. }, Leg::Line { .. }) => None,
        (Leg::Line { a, .. }, Leg::Arc { c, z, a: on, .. }) | (Leg::Arc { c, z, a: on, .. }, Leg::Line { a, .. }) => {
            let d = if matches!(one, Leg::Line { .. }) { one.heading(0.0) } else { two.heading(0.0) };
            let (foot, r) = (a + d * d.dot(c - a), on.dist(c));
            let touches = (foot.dist(c) - r).abs() < SAME * r.max(1.0);
            (d.dot(z).abs() < SMOOTH && flat(a, c, z) && touches).then_some(foot)
        }
        (Leg::Arc { c, z, a, .. }, Leg::Arc { c: c2, z: z2, a: a2, .. }) => {
            let (r, r2, apart) = (a.dist(c), a2.dist(c2), c.dist(c2));
            let touches = [r + r2, (r - r2).abs()].iter().any(|d| (d - apart).abs() < SAME * r.max(r2).max(1.0));
            if z.cross(z2).len() > SMOOTH || !flat(c2, c, z) || apart < WELD || !touches {
                return None;
            }
            let to = (c2 - c).unit() * r;
            Some(if (c + to).dist(near) < (c - to).dist(near) { c + to } else { c - to })
        }
    }
}

/// The points of the profile at one place along the path, in order, and the plane they are in,
/// which faces along the path.
#[derive(Clone)]
struct Ring {
    points: Vec<V3>,
    flat: Flat,
}

/// The solid a profile sweeps along a path. The profile is in `plane`, which the path crosses at
/// right angles `at` this far along it or before it begins, and keeps its place beside the path.
pub fn sweep(
    registry: &mut Registry,
    plane: &Frame,
    profile: &Profile,
    path: &Path,
    at: f64,
    ends: &Ends,
) -> Result<Solid> {
    check_profile(profile)?;
    let mut pieces: Vec<Leg> = path.pieces.iter().map(|(p, _)| *p).collect();
    let n = pieces.len();
    let corners = corners(path)?;
    // Lines with a corner between them that begin past the profile end where they did, and the first
    // one begins at the profile.
    if at == 0.0 && corners.contains(&true) && pieces.iter().all(|p| matches!(p, Leg::Line { .. })) {
        let (z, from) = (path.sets_off(), pieces[0].at(0.0));
        pieces[0] = pieces[0].between(from + z * z.dot(plane.o - from), pieces[0].at(1.0));
    }

    // Where the profile is when it sets out along each piece. From piece to piece it is turned as
    // little as the path turns, so that at a corner both sides meet in the plane half way.
    let turn = |v: V3, from: V3, to: V3| {
        let axis = from.cross(to);
        if axis.len() < 1e-12 { v } else { Frame::rotation(V3::ZERO, axis, axis.len().atan2(from.dot(to))).point(v) }
    };
    let (mut home, mut before) = (n - 1, 0.0);
    for (i, piece) in pieces.iter().enumerate() {
        let t = (at - before) / piece.len();
        let near = WELD / piece.len();
        if t > -near && t < 1.0 + near && piece.heading(t.clamp(0.0, 1.0)).cross(plane.z).len() < 2.0 * SMOOTH {
            home = i;
            break;
        }
        if i + 1 < n {
            before += piece.len();
        }
    }
    let t = ((at - before) / pieces[home].len()).clamp(0.0, 1.0);
    let here = Frame::new(pieces[home].at(t), pieces[home].heading(t), plane.x);
    // A path that begins past the profile moves it from where it is, as if the two were tied
    // together. It then is this far from its place on the path, all the way.
    let off = here.z.dot(plane.o - here.o);
    let off = if off.abs() < WELD { 0.0 } else { off };
    if off != 0.0 && corners.contains(&true) {
        let why = "A sweep round a corner of a path that begins past its profile";
        return Err(KernelError::Unsupported(why.into()));
    }
    let here = Frame { o: here.o + here.z * off, ..here };
    // What the profile's x axis is at the start of a piece, from what it is further along it.
    let back = |piece: &Leg, x: V3, t: f64| match *piece {
        Leg::Line { .. } => x,
        Leg::Arc { z, sweep, .. } => Frame::rotation(V3::ZERO, z, -sweep * t).point(x),
    };
    let mut starts = vec![here; n];
    let set = |piece: &Leg, x: V3| Frame::new(piece.at(0.0) + piece.heading(0.0) * off, piece.heading(0.0), x);
    starts[home] = set(&pieces[home], back(&pieces[home], here.x, t));
    for i in (0..home).rev() {
        let x = turn(starts[i + 1].x, pieces[i + 1].heading(0.0), pieces[i].heading(1.0));
        starts[i] = set(&pieces[i], back(&pieces[i], x, 1.0));
    }
    let leaves = |i: usize, start: &Frame| match pieces[i] {
        Leg::Line { b, .. } => Frame { o: b + start.z * off, ..*start },
        Leg::Arc { c, z, sweep, .. } => Frame::rotation(c, z, sweep).then(start),
    };
    for i in home + 1..n {
        let x = turn(leaves(i - 1, &starts[i - 1]).x, pieces[i - 1].heading(1.0), pieces[i].heading(0.0));
        starts[i] = set(&pieces[i], x);
    }
    if path.closed && n > 1 {
        let x = turn(leaves(n - 1, &starts[n - 1]).x, pieces[n - 1].heading(1.0), pieces[0].heading(0.0));
        if x.dist(starts[0].x) > SMOOTH {
            return Err(KernelError::Unsupported("A sweep along a closed path that twists the profile".into()));
        }
    }
    // The profile as the first plane sees it. Facing the other way, left and right change places.
    let local = |p: V2| here.flat(plane.at(p));
    let mirrored = here.z.dot(plane.z) < 0.0;
    let profile = profile.mapped(local, mirrored);
    let Some(loops) = profile.plain() else {
        return Err(KernelError::Unsupported("Sweeping a profile with an ellipse or a spline round it".into()));
    };

    // Each arc with the half plane it turns: its frame, and the profile there as distance from the
    // axis and height.
    let halves: Vec<Option<(Frame, Profile)>> = pieces
        .iter()
        .zip(&starts)
        .map(|(piece, start)| {
            let Leg::Arc { c, z, a, .. } = *piece else { return Ok(None) };
            let axis = Frame::new(c, z, a - c);
            let half = profile.mapped(|p| half_plane(&axis, start, p), true);
            // Out of the half plane, only level and upright lines still turn into surfaces that
            // have a name.
            let plain = |(curve, _): &(Stretch, Label)| match curve.plain() {
                Some(Curve::Line { a, b }) => (a.x - b.x).abs().min((a.y - b.y).abs()) < WELD,
                _ => false,
            };
            if off != 0.0 && !half.curves().all(plain) {
                let why = "A sweep along an arc that begins past a profile with round or slanting sides";
                return Err(KernelError::Unsupported(why.into()));
            }
            if crosses_axis(&half) {
                return Err(KernelError::Impossible(
                    "A bend of the path is too tight for the profile: it reaches over the centre of the bend.".into(),
                ));
            }
            Ok(Some((axis, half)))
        })
        .collect::<Result<_>>()?;

    // The edge round a corner is two halves that end where the surfaces on both sides of the corner
    // touch: over and under the centre.
    let mut over: Vec<Option<V3>> = vec![None; n];
    for (i, j) in path.joints().filter(|(i, _)| corners[*i]) {
        over[j] = Some(pieces[i].heading(1.0).cross(pieces[j].heading(0.0)).unit());
    }
    let outline = outline(&profile.loops, |curve| {
        let Some(Curve::Arc { c, r, start, sweep }) = curve.plain() else { return vec![0.0, 1.0] };
        let dials: Vec<Dial> = starts
            .iter()
            .zip(&halves)
            .map(|(at, half)| match half {
                None => Dial::flat(at, c),
                Some((axis, _)) => {
                    // Seen in the half plane the angles run the other way.
                    let to = |p: V2| half_plane(axis, at, p);
                    Dial::tube(axis, to(c), r).mirrored((to(c + v2(1.0, 0.0)) - to(c)).angle())
                }
            })
            .collect();
        let mut extra = Vec::new();
        if sweep.abs() > TAU - 1e-9 {
            for (at, over) in starts.iter().zip(&over) {
                let angle = over.map(|over| at.y.dot(over).atan2(at.x.dot(over)));
                extra.extend(angle.into_iter().flat_map(|a| [a, a + PI]));
            }
        }
        registry.agreed(&dials, start, sweep, &extra)
    });
    let flat_outline: Vec<V2> = outline.iter().flatten().map(|(p, _)| *p).collect();

    // The rings, and from which to which each piece goes.
    let place = |frame: &Frame| Ring {
        points: flat_outline.iter().map(|p| frame.at(*p)).collect(),
        flat: Flat::through(frame.o, frame.z),
    };
    let mut rings: Vec<Ring> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mitre = |i: usize, j: usize| {
        let (from, to) = (pieces[i].heading(1.0), pieces[j].heading(0.0));
        let flat = Flat::through(starts[j].o, from + to);
        let points = place(&starts[j]).points.iter().map(|&p| p - to * (flat.dist(p) / flat.n.dot(to))).collect();
        Ring { points, flat }
    };
    let last = path.closed && n > 1 && corners[n - 1];
    rings.push(if last { mitre(n - 1, 0) } else { place(&starts[0]) });
    for (i, piece) in pieces.iter().enumerate() {
        let from = rings.len() - 1;
        if let Leg::Arc { c, z, sweep, .. } = *piece {
            let (axis, _) = halves[i].as_ref().expect("an arc has a half plane");
            let circle = Curve::Arc { c: v2(0.0, 0.0), r: 1.0, start: 0.0, sweep };
            let turns = registry.stops(axis, &circle);
            let at = |t: f64| place(&Frame::rotation(c, z, sweep * t).then(&starts[i]));
            if piece.full() {
                rings[0] = at(turns[0]);
            }
            rings.extend(turns[1..turns.len() - 1].iter().map(|&t| at(t)));
        }
        let round = path.closed && i == n - 1;
        rings.push(if round {
            rings[0].clone()
        } else if i + 1 < n && corners[i] {
            mitre(i, i + 1)
        } else if i + 1 < n {
            place(&starts[i + 1])
        } else {
            place(&leaves(i, &starts[i]))
        });
        spans.push((from, rings.len() - 1));
        if let Leg::Line { .. } = piece {
            let (low, high) = (&rings[from], &rings[rings.len() - 1]);
            if low.points.iter().zip(&high.points).any(|(p, q)| (*q - *p).dot(piece.heading(0.0)) < WELD) {
                return Err(KernelError::Impossible(
                    "The path has a line that is too short for the profile to get round the corners at its ends."
                        .into(),
                ));
            }
        }
    }

    let simple = path.is_simple(&profile);
    let mut faces: Vec<Face> = Vec::new();
    for (i, (_, name)) in path.pieces.iter().enumerate() {
        let holes = profile.loops.iter().enumerate().flat_map(|(k, l)| l.iter().map(move |_| k > 0));
        for ((curve, label), hole) in loops.iter().flatten().zip(holes) {
            let settled = ends.ways.settled().iter().find(|(side, _)| side == label);
            let label: Label = format!("{label}:{name}").into();
            // Where a corner is before the piece, it begins in the plane half way round that.
            let before = (i + n - 1) % n;
            let from = if corners[before] { pieces[before].heading(1.0) } else { V3::ZERO };
            let mut face = match &halves[i] {
                None => Face { run: starts[i].z, ..side(&starts[i], curve, &label) },
                Some((axis, _)) => {
                    let half = curve.mapped(|p| half_plane(axis, &starts[i], p), true).reversed();
                    Face { run: axis.z, ..turned(axis, &half, &label) }
                }
            };
            face.up = from + pieces[i].heading(0.0);
            if let (0, true, Some((_, left))) = (i, simple || !hole, settled) {
                face.settled = Some((rings[spans[0].0].flat.flipped(), *left));
            }
            if let Curve::Arc { c, r, .. } = *curve
                && curve.is_circle()
            {
                let next = (i + 1) % n;
                for (over, ring) in [(over[i], spans[i].0), (over[next], spans[i].1)] {
                    let Some(over) = over else { continue };
                    let (centre, flat) = (starts[i].at(c), rings[ring].flat);
                    let centre = centre - starts[i].z * (flat.dist(centre) / flat.n.dot(starts[i].z));
                    face.halves.extend([centre + over * r, centre - over * r]);
                }
            }
            // Up to 0.1.4 no path was simple.
            if hole && !(simple && matches!(ends.ways, Ways::Settled(_))) && ends.ranks[0] != ends.ranks[1] {
                face.rank = 2 * ends.ranks[0];
            }
            faces.push(face);
        }
    }

    if !path.closed {
        note_back(&mut faces, &outline, [&rings[0].points, &rings[rings.len() - 1].points]);
    }

    // Flat sides that go on in the same plane are one face.
    let sides = profile.curves().count();
    let mut same: Vec<u32> = (0..faces.len() as u32).collect();
    for (i, j) in path.joints() {
        for side in 0..sides {
            let (a, b) = (same[i * sides + side], same[j * sides + side]);
            let (one, two) = (&faces[a as usize], &faces[b as usize]);
            if let (&Surface::Plane { o, .. }, Surface::Plane { .. }) = (&one.surface, &two.surface)
                && one.surface.same(&two.surface).is_some()
                && one.normal(o).dot(two.normal(o)) > 0.0
            {
                same.iter_mut().filter(|s| **s == b).for_each(|s| *s = a);
                // It was swept in more than one direction.
                faces[a as usize].run = V3::ZERO;
            }
        }
    }

    // A path that sets out from the profile round a bend carries its axes along to the other end.
    let begins = at < WELD && off == 0.0;
    let carried = begins && matches!(pieces[0], Leg::Arc { .. });
    let last = leaves(n - 1, &starts[n - 1]).dir(starts[0].local_dir(ends.up));
    let ups = [if begins { ends.up } else { V3::ZERO }, if carried { last } else { V3::ZERO }];
    let tube = Tube { outline: &outline, rings: &rings, faces: &faces, same: &same, sides, ups };
    let (pairs, ends) = (conflicts(path, &pieces, &spans, &tube)?, (!path.closed).then_some(ends));
    let solid = if pairs.is_empty() {
        tube.part(0, &spans, ends)?.dissolve()
    } else {
        // In parts that are clear of themselves, or else piece by piece.
        let mut cuts = vec![0];
        for i in 1..n {
            if pairs.iter().any(|&(a, b)| b == i && a >= cuts[cuts.len() - 1]) {
                cuts.push(i);
            }
        }
        cuts.push(n);
        tube.united(&spans, &cuts, ends).or_else(|_| tube.united(&spans, &(0..=n).collect::<Vec<_>>(), ends))?
    };
    solid.check()?;
    Ok(solid)
}

/// How a profile turns about a straight path while it goes along it.
#[derive(Clone, Debug)]
pub struct Twist {
    /// By the right hand about the way it goes, and all of it on each side of the profile, evenly.
    pub angle: f64,
    /// Where one line of the path ends and the next goes on. The sides are parted there, and at the profile.
    pub joints: Vec<V3>,
}

/// The solid a profile makes that turns while it goes along a straight path. The rest is as for [`sweep`], which
/// makes it where the profile is round the path, as in Fusion.
pub fn twisted(
    registry: &mut Registry,
    plane: &Frame,
    profile: &Profile,
    (path, at): (&Path, f64),
    twist: &Twist,
    ends: &Ends,
) -> Result<Solid> {
    check_profile(profile)?;
    let oval = || KernelError::Unsupported("Sweeping a profile with an ellipse or a spline round it".into());
    let [(Leg::Line { a, b }, name)] = &path.pieces[..] else {
        return Err(KernelError::Unsupported("A sweep with a twist along a path with a bend".into()));
    };
    let (z, len) = ((*b - *a).unit(), a.dist(*b));
    let middle = plane.flat(*a + z * z.dot(plane.o - *a));
    let round =
        |c: &Curve| matches!(c, Curve::Arc { c, sweep, .. } if c.dist(middle) < WELD && sweep.abs() > TAU - 1e-9);
    if profile.plain().ok_or_else(oval)?.iter().flatten().all(|(curve, _)| round(curve)) {
        return sweep(registry, plane, profile, path, at, ends);
    }
    // On the path, in the plane of the profile.
    let home = Frame::new(*a + z * z.dot(plane.o - *a), z, plane.x);
    let mirrored = home.z.dot(plane.z) < 0.0;
    let loops = profile.mapped(|p| home.flat(plane.at(p)), mirrored).plain().ok_or_else(oval)?;
    let [back, on] = [at, len - at].map(|long| if long > WELD { long } else { 0.0 });

    let mut stops: Vec<f64> = twist.joints.iter().map(|p| z.dot(*p - home.o)).chain([-back, 0.0, on]).collect();
    stops.retain(|s| (-back..=on).contains(s));
    stops.sort_by(f64::total_cmp);
    stops.dedup_by(|a, b| *a - *b < WELD);
    let middle = stops.partition_point(|s| *s < -WELD);
    let (mut patches, mut sides, mut halves) = (Vec::new(), Vec::new(), Vec::new());
    for (i, w) in stops.windows(2).enumerate() {
        let (long, part) = match (i < middle, i + 1 == middle, i == middle) {
            (true, true, _) => (back, "back:".to_owned()),
            (true, ..) => (back, format!("back.{}:", middle - 1 - i)),
            (_, _, true) => (on, String::new()),
            _ => (on, format!("{}:", i - middle)),
        };
        for (curve, label) in loops.iter().flatten() {
            let settled = ends.ways.settled().iter().find(|(side, _)| side == label).filter(|_| i == 0 && back == 0.0);
            sides.push(settled.map(|(_, left)| (Flat::through(home.o, -z), *left)));
            let curve = match *curve {
                Curve::Line { a, b } => NurbsCurve::line(v3(a.x, a.y, 0.0), v3(b.x, b.y, 0.0)),
                Curve::Arc { c, r, start, sweep } => {
                    NurbsCurve::arc(&Frame::translation(v3(c.x, c.y, 0.0)), r, start, sweep)
                }
            };
            // Where it turns faster on one side than on the other, the edge between the two is a hollow one on one
            // side of such a point and a ridge on the other.
            if i == middle && i > 0 && (back - on).abs() > WELD {
                halves.extend(Helical::new(home, curve.clone(), twist.angle / long, w[0], w[1])?.level());
            }
            let surface = FreeForm::helical(home, curve, twist.angle / long, w[0], w[1])?;
            patches.push(Patch { surface: surface.into(), label: format!("{label}:{part}{name}").into() });
        }
    }
    let up = if back == 0.0 { ends.up } else { V3::ZERO };
    let cap = |s: f64, out: V3, label: &Label, rank: i32, up: V3| Cap {
        plane: Flat::through(home.o + z * s, out),
        label: label.clone(),
        rank,
        up,
    };
    let caps = [cap(-back, -z, &ends.start, ends.ranks[0], up), cap(on, z, &ends.end, ends.ranks[1], V3::ZERO)];
    let mut solid = sew_halved(registry, &patches, &caps, &halves)?;
    for (face, settled) in solid.faces.iter_mut().zip(sides) {
        (face.run, face.settled) = (z, settled);
    }
    Ok(solid)
}

/// A point of the profile where a piece begins, as distance from the axis of the piece and height
/// along it.
fn half_plane(axis: &Frame, start: &Frame, p: V2) -> V2 {
    let q = axis.local(start.at(p));
    v2(q.x.hypot(q.y).copysign(q.x), q.z)
}

/// For each piece, whether there is a corner between it and the next.
fn corners(path: &Path) -> Result<Vec<bool>> {
    let mut out = vec![false; path.pieces.len()];
    for (i, j) in path.joints() {
        let (one, two) = (&path.pieces[i].0, &path.pieces[j].0);
        let (from, to) = (one.heading(1.0), two.heading(0.0));
        if from.cross(to).len() < SMOOTH {
            if from.dot(to) < 0.0 {
                return Err(KernelError::Impossible("The path folds back on itself.".into()));
            }
            continue;
        }
        if [one, two].iter().any(|p| matches!(p, Leg::Arc { .. })) {
            return Err(KernelError::Unsupported("A sweep round a corner between an arc and another curve".into()));
        }
        out[i] = true;
    }
    Ok(out)
}

/// The points and faces of a sweep, from which the solid of any part of it is made.
struct Tube<'a> {
    outline: &'a [Vec<(V2, usize)>],
    rings: &'a [Ring],
    /// All of the first piece, then all of the second, and so on.
    faces: &'a [Face],
    /// For each of them, the one it is a part of.
    same: &'a [u32],
    sides: usize,
    /// The way y points in a sketch on either end, see `Face::up`.
    ups: [V3; 2],
}

impl Tube<'_> {
    /// The solid over some pieces that follow on each other, `first` the number of the first one.
    /// It has no ends if `ends` is none.
    fn part(&self, first: usize, spans: &[(usize, usize)], ends: Option<&Ends>) -> Result<Solid> {
        let mut pool = Pool::default();
        let (low, high) = (spans[0].0, spans[spans.len() - 1].1);
        let ids: Vec<Vec<u32>> =
            self.rings[low..=high].iter().map(|r| r.points.iter().map(|&p| pool.add(p)).collect()).collect();
        let mut faces = self.faces.to_vec();
        let mut facets = Vec::new();
        for (piece, (from, to)) in spans.iter().enumerate() {
            for k in *from..*to {
                let (here, there) = (&ids[k - low], &ids[k + 1 - low]);
                let mut base = 0;
                for points in self.outline {
                    for i in 0..points.len() {
                        let (p, q) = (base + i, base + (i + 1) % points.len());
                        let face = self.same[(first + piece) * self.sides + points[i].1];
                        push_facet(&mut facets, &pool, vec![here[p], here[q], there[q], there[p]], face);
                    }
                    base += points.len();
                }
            }
        }
        if let Some(ends) = ends {
            let caps = [(low, &ends.start, true, self.ups[0]), (high, &ends.end, false, self.ups[1])];
            for ((ring, label, back, up), rank) in caps.into_iter().zip(ends.ranks) {
                let flat = if back { self.rings[ring].flat.flipped() } else { self.rings[ring].flat };
                let mut rest = &ids[ring - low][..];
                let mut loops = Vec::new();
                for points in self.outline {
                    let (this, others) = rest.split_at(points.len());
                    loops.push(if back { this.iter().rev().copied().collect() } else { this.to_vec() });
                    rest = others;
                }
                facets.push(Facet::new(flat, loops, faces.len() as u32));
                let surface = Surface::Plane { o: flat.n * flat.d, n: flat.n };
                faces.push(Face { rank, up, ..Face::new(surface, false, label.clone()) });
            }
        }
        let solid = Solid { points: pool.points, facets, faces };
        solid.check().map_err(|_| into_itself())?;
        Ok(solid)
    }

    /// The solid of all pieces, united from the parts between these pieces. Parts can meet in no more
    /// than an edge until others are there, so each time it takes the first one that can be united.
    fn united(&self, spans: &[(usize, usize)], cuts: &[usize], ends: Option<&Ends>) -> Result<Solid> {
        let mut parts = Vec::new();
        for w in cuts.windows(2) {
            let mut own =
                Ends { start: "joint".into(), end: "joint".into(), ranks: [0, 0], ways: Ways::RANKS, up: V3::ZERO };
            if let Some(ends) = ends {
                if w[0] == 0 {
                    (own.start, own.ranks[0]) = (ends.start.clone(), ends.ranks[0]);
                }
                if w[1] == spans.len() {
                    (own.end, own.ranks[1]) = (ends.end.clone(), ends.ranks[1]);
                }
            }
            parts.push(self.part(w[0], &spans[w[0]..w[1]], Some(&own))?.dissolve());
        }
        let mut whole = parts.remove(0);
        while !parts.is_empty() {
            let next = |(i, part): (usize, &Solid)| Some((i, combine(&whole, part, Op::Union).ok()?));
            let (i, more) = parts.iter().enumerate().find_map(next).ok_or_else(into_itself)?;
            whole = more;
            parts.remove(i);
        }
        Ok(whole)
    }
}

fn into_itself() -> KernelError {
    KernelError::Unsupported("A sweep that runs into itself this way".into())
}

/// The pieces of a sweep that run into each other or lie against each other. Those that follow on each
/// other can only do that where one turns more than half way round.
fn conflicts(path: &Path, pieces: &[Leg], spans: &[(usize, usize)], tube: &Tube) -> Result<Vec<(usize, usize)>> {
    let mut out = Vec::new();
    let n = pieces.len();
    let ends = Ends { start: "start".into(), end: "end".into(), ranks: [0, 0], ways: Ways::RANKS, up: V3::ZERO };
    let bounds: Vec<Bounds> =
        spans.iter().map(|(a, b)| Bounds::of(tube.rings[*a..=*b].iter().flat_map(|r| &r.points).copied())).collect();
    let wide = |i: usize| matches!(pieces[i], Leg::Arc { sweep, .. } if sweep > PI + SMOOTH);
    let mut parts: Vec<Option<Solid>> = vec![None; n];
    for i in 0..n {
        for j in i + 1..n {
            let next = j == i + 1 || (path.closed && i == 0 && j == n - 1);
            if (next && !wide(i) && !wide(j)) || !bounds[i].touches(&bounds[j], WELD) {
                continue;
            }
            for k in [i, j] {
                if parts[k].is_none() {
                    parts[k] = Some(tube.part(k, &spans[k..=k], Some(&ends))?.dissolve());
                }
            }
            let (Some(one), Some(two)) = (&parts[i], &parts[j]) else { continue };
            let both = combine(one, two, Op::Intersection).map_err(|_| into_itself())?;
            if both.facet_volume() > 1e-9 || lie_together(one, two) {
                out.push((i, j));
            }
        }
    }
    Ok(out)
}

/// Whether two solids that do not overlap have a piece of a flat side against each other.
fn lie_together(one: &Solid, two: &Solid) -> bool {
    let theirs = two.triangles();
    let corners = |solid: &Solid, t: [u32; 3]| t.map(|v| solid.points[v as usize]);
    one.triangles().into_iter().any(|(t, f)| {
        let flat = one.facets[f as usize].flat;
        let against = |other: &Flat| other.n.dist(-flat.n) < 1e-8 && (other.d + flat.d).abs() < WELD;
        theirs.iter().filter(|(_, g)| against(&two.facets[*g as usize].flat)).any(|&(u, _)| {
            // What is left of theirs inside each side of ours.
            let ours = corners(one, t);
            let mut left = corners(two, u).to_vec();
            for i in 0..3 {
                let inward = flat.n.cross(ours[(i + 1) % 3] - ours[i]).unit();
                let depth = |p: V3| inward.dot(p - ours[i]);
                let mut kept = Vec::new();
                for k in 0..left.len() {
                    let (p, q) = (left[k], left[(k + 1) % left.len()]);
                    let (a, b) = (depth(p), depth(q));
                    if a > 0.0 {
                        kept.push(p);
                    }
                    if (a > 0.0) != (b > 0.0) {
                        kept.push(p.lerp(q, a / (a - b)));
                    }
                }
                left = kept;
            }
            let area = (1..left.len()).map(|k| (left[k - 1] - left[0]).cross(left[k] - left[0]).len()).sum::<f64>();
            area > 1e-6
        })
    })
}
