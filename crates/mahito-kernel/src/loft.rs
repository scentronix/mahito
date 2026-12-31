//! The sides of a loft, as Fusion shapes them between its sections. Everything here was measured:
//! `docs/design.md` says what, and what was not is refused.

use std::f64::consts::{PI, TAU};

use crate::build::{Curve, Ends, Loop};
use crate::math::{Frame, V2, V3, v2, v3};
use crate::nurbs::{Nurbs, NurbsCurve};
use crate::sew::{Cap, Patch};
use crate::solid::{KernelError, Label, Result};
use crate::surface::Flat;

/// What a loft goes through.
#[derive(Clone, Debug)]
pub enum Section {
    /// All that is round a flat region.
    Region { plane: Frame, outline: Loop<Curve> },
    /// Only the first and the last can be a point. The normal is that of the sketch it is in.
    Point { at: V3, normal: V3 },
}

/// How the sides leave the first section, and come to the last.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leave {
    /// As the sections have it. At a point that is sharp.
    Free,
    /// At an angle to the normal of the section, away from its middle.
    Direction { angle: f64, weight: f64 },
    /// Level with the plane of a point.
    Level { weight: f64 },
}

/// An arc next to something that goes on evenly is in this many pieces for a quarter turn, so that its
/// angle does so too. With a direction its speeds are cubics, which so many pieces come 6e-6 cm close to, and
/// twice as many 8e-7.
const EVEN: usize = 24;

/// Fusion lets the speeds of a circle go by a polynomial for each of these parts.
const QUARTERS: usize = 4;

fn needs(what: &str) -> KernelError {
    KernelError::Unsupported(what.to_owned())
}

fn impossible(why: &str) -> KernelError {
    KernelError::Impossible(why.to_owned())
}

/// One curve round a section, in space.
#[derive(Clone, Debug)]
enum Piece {
    Line([V3; 2]),
    /// About the frame's z axis, from its x axis to the left.
    Arc {
        frame: Frame,
        r: f64,
        sweep: f64,
    },
}

impl Piece {
    fn at(&self, t: f64) -> V3 {
        match self {
            Piece::Line([a, b]) => a.lerp(*b, t),
            Piece::Arc { frame, r, sweep } => {
                let (s, c) = (sweep * t).sin_cos();
                frame.point(v3(r * c, r * s, 0.0))
            }
        }
    }

    /// The way it goes at its beginning and its end.
    fn ways(&self) -> [V3; 2] {
        match self {
            Piece::Line([a, b]) => [(*b - *a).unit(); 2],
            Piece::Arc { frame, sweep, .. } => [0.0, *sweep].map(|a| {
                let (s, c) = a.sin_cos();
                frame.dir(v3(-s, c, 0.0))
            }),
        }
    }
}

/// A section with its curves in order, to the left about the way the loft goes.
#[derive(Clone, Debug)]
struct Ring {
    n: V3,
    centre: V3,
    pieces: Vec<Piece>,
    labels: Vec<Label>,
    /// Whether the loft goes against the normal of the plane it was drawn in.
    against: bool,
}

#[derive(Clone, Debug)]
enum Place {
    Ring(Ring),
    Point { at: V3, normal: V3 },
}

impl Ring {
    /// How far each corner between lines goes out where every side goes out by one, so further than that.
    fn corners(&self) -> impl Iterator<Item = V3> + '_ {
        let n = self.pieces.len();
        (0..n).map(move |i| {
            let sides = [self.pieces[(i + n - 1) % n].ways()[1], self.pieces[i].ways()[0]];
            let [a, b] = sides.map(|way| way.cross(self.n));
            (a + b) * (1.0 / (1.0 + a.dot(b)))
        })
    }

    /// Where the outline would balance if it were a wire.
    fn balance(&self) -> V3 {
        let [Piece::Line(_), ..] = self.pieces[..] else { return self.centre };
        let sides = || self.pieces.iter().map(|p| [p.at(0.0), p.at(1.0)]);
        let sum = sides().fold(V3::ZERO, |sum, [a, b]| sum + (a + b) * (0.5 * a.dist(b)));
        sum * (1.0 / sides().map(|[a, b]| a.dist(b)).sum::<f64>())
    }
}

impl Place {
    fn ring_mut(&mut self) -> Option<&mut Ring> {
        match self {
            Place::Ring(ring) => Some(ring),
            Place::Point { .. } => None,
        }
    }

    fn ring(&self) -> Option<&Ring> {
        match self {
            Place::Ring(ring) => Some(ring),
            Place::Point { .. } => None,
        }
    }
}

/// What a value is all along each curve of a section. Those of one place in the row have the same
/// weights in every section, so sums of their control points are sums of what they are.
type Row = Vec<NurbsCurve>;

fn sum(parts: &[(f64, &Row)]) -> Row {
    let mut out = parts[0].1.clone();
    for (e, curve) in out.iter_mut().enumerate() {
        for (i, p) in curve.points.iter_mut().enumerate() {
            *p = parts.iter().fold(V3::ZERO, |sum, (k, row)| sum + row[e].points[i] * *k);
        }
    }
    out
}

fn mapped(row: &Row, map: impl Fn(V3) -> V3) -> Row {
    let put = |c: &NurbsCurve| NurbsCurve { points: c.points.iter().map(|p| map(*p)).collect(), ..c.clone() };
    row.iter().map(put).collect()
}

/// The sides of a loft through its sections, and the flat ends it has.
pub fn loft(sections: &[Section], leave: [Leave; 2], closed: bool, ends: &Ends) -> Result<(Vec<Patch>, Vec<Cap>)> {
    if sections.len() < 2 {
        return Err(impossible("A loft needs two sections or more."));
    }
    let point = |s: &Section| matches!(s, Section::Point { .. });
    if sections[1..sections.len() - 1].iter().any(point) || closed && sections.iter().any(point) {
        return Err(impossible("Only the first and the last section of a loft that is not closed can be a point."));
    }
    if sections.iter().all(point) {
        return Err(impossible("A loft needs a section that is not a point."));
    }
    if closed && sections.len() < 3 {
        return Err(needs("A closed loft through less than three sections"));
    }
    let mut places = oriented(sections, closed)?;
    matched(&mut places, closed)?;
    let labels = places.iter().filter_map(Place::ring).find(|r| !r.labels.is_empty()).map(|r| r.labels.clone());
    let labels = labels.unwrap_or_default();
    let free = leave == [Leave::Free; 2];
    let even = if leave.iter().any(|l| matches!(l, Leave::Direction { .. })) {
        2 * EVEN
    } else if !free || places.len() > 2 && places.iter().any(|p| p.ring().is_none()) {
        EVEN
    } else {
        0
    };
    let mut rows = rows(&places, even, bowed(&places, leave));
    if closed {
        rows.push(rows[0].clone());
        places.push(places[0].clone());
    }
    let (rows, degree, knots) = ruled_or_curved(&places, rows, leave, closed)?;
    // All circles run as the first was drawn: about the way the loft goes, or against it. Where there is no end the
    // first is a seam, which runs as the side does.
    let against = places.iter().find_map(Place::ring).is_some_and(|r| r.against);
    let run = |c: &NurbsCurve| if against && closed { c.reversed() } else { c.clone() };
    let patches = (0..labels.len()).map(|e| {
        let curves: Vec<NurbsCurve> = rows.iter().map(|row| run(&row[e])).collect();
        let surface = Nurbs::over(&curves, degree, knots.clone())?;
        Ok(Patch { surface: surface.into(), label: labels[e].clone() })
    });
    // Only on a cylinder or cone, or a part of one, a circle runs about the way the loft goes at the start and
    // against it at the end, as with an extrusion that has a taper. It may lean, but between parallel planes.
    let alike = |(one, two): (&Piece, &Piece)| match (one, two) {
        (Piece::Arc { frame: a, sweep, .. }, Piece::Arc { frame: b, sweep: other, .. }) => {
            (sweep - other).abs() < 1e-6 && a.z.dist(b.z) < 1e-6 && a.x.dist(b.x) < 1e-6
        }
        (Piece::Line(_), Piece::Line(_)) => true,
        _ => false,
    };
    let mut rings = places.iter().filter_map(Place::ring);
    let first = rings.next().map_or(&[][..], |ring| &ring.pieces);
    let plain = degree == 1
        && first.iter().any(|p| matches!(p, Piece::Arc { .. }))
        && rings.all(|ring| first.iter().zip(&ring.pieces).all(alike));
    let ranks = [ends.ranks[0], ends.ranks[usize::from(!plain)]];
    let caps = [(0, &ends.start, ranks[0]), (places.len() - 1, &ends.end, ranks[1])];
    let caps = caps.into_iter().filter(|_| !closed).filter_map(|(i, label, rank)| {
        let ring = places[i].ring()?;
        let rank = if against && !plain { -rank } else { rank };
        Some(Cap { plane: Flat::through(ring.centre, ring.n), label: label.clone(), rank, up: V3::ZERO })
    });
    Ok((patches.collect::<Result<_>>()?, caps.collect()))
}

/// The sections with their curves in space, each to the left about the way the loft goes there.
fn oriented(sections: &[Section], closed: bool) -> Result<Vec<Place>> {
    let middle = |s: &Section| match s {
        Section::Point { at, .. } => *at,
        Section::Region { plane, outline } => match outline[..] {
            [(Curve::Arc { c, .. }, _)] => plane.at(c),
            _ => {
                let corners = outline.iter().fold(V2::default(), |sum, (c, _)| sum + c.at(0.0));
                plane.at(corners * (1.0 / outline.len() as f64))
            }
        },
    };
    let middles: Vec<V3> = sections.iter().map(middle).collect();
    let n = middles.len();
    let way = |i: usize| (middles[(i + 1) % n] - middles[i % n]).unit();
    let place = |(i, section): (usize, &Section)| {
        let (plane, outline) = match section {
            Section::Point { at, normal } => return Ok(Place::Point { at: *at, normal: *normal }),
            Section::Region { plane, outline } => (plane, outline),
        };
        let before = if i > 0 || closed { way(i + n - 1) } else { V3::ZERO };
        let after = if i + 1 < n || closed { way(i) } else { V3::ZERO };
        let along = (before + after).dot(plane.z);
        if along.abs() < 1e-3 {
            return Err(needs("A loft that runs along the plane of a section"));
        }
        let mut curves = outline.clone();
        let left = curves.iter().map(|(c, _)| c.swept_area()).sum::<f64>() > 0.0;
        if left != (along > 0.0) {
            curves = curves.iter().rev().map(|(c, label)| (c.reversed(), label.clone())).collect();
        }
        let up = plane.z * along.signum();
        let space = |c: &Curve| match *c {
            Curve::Line { a, b } => Piece::Line([plane.at(a), plane.at(b)]),
            Curve::Arc { c, r, start, sweep } => {
                // Fusion's circles begin on the left.
                let whole = sweep.abs() > TAU - 1e-9;
                let begin = if whole { c - v2(r, 0.0) } else { c + v2(start.cos(), start.sin()) * r };
                let frame = Frame::new(plane.at(c), plane.z * sweep.signum(), plane.at(begin) - plane.at(c));
                Piece::Arc { frame, r, sweep: sweep.abs() }
            }
        };
        let pieces: Vec<Piece> = curves.iter().map(|(c, _)| space(c)).collect();
        let whole = matches!(pieces[..], [Piece::Arc { sweep, .. }] if sweep > TAU - 1e-9);
        // Fusion may make one side of two that are smooth.
        let smooth = |k: usize| {
            let (last, next) = (pieces[k].ways()[1], pieces[(k + 1) % pieces.len()].ways()[0]);
            last.cross(next).len() < 1e-6 && last.dot(next) > 0.0
        };
        if !whole && (0..pieces.len()).any(smooth) {
            return Err(needs("A loft of a section whose edges run into each other without a corner"));
        }
        let labels = curves.into_iter().map(|(_, label)| label).collect();
        Ok(Place::Ring(Ring { n: up, centre: middles[i], pieces, labels, against: along < 0.0 }))
    };
    sections.iter().enumerate().map(place).collect()
}

/// The least turn that brings one direction to another.
fn turn(from: V3, to: V3) -> Result<Frame> {
    let axis = from.cross(to);
    if axis.len() < 1e-9 {
        if from.dot(to) < 0.0 {
            return Err(needs("A loft that turns right round between two sections"));
        }
        return Ok(Frame::WORLD);
    }
    Ok(Frame::rotation(V3::ZERO, axis, axis.len().atan2(from.dot(to))))
}

/// Lets each section begin where the one before it does, with a curve for every one of its.
fn matched(places: &mut [Place], closed: bool) -> Result<()> {
    let round = |ring: &Ring| matches!(ring.pieces[..], [Piece::Arc { sweep, .. }] if sweep > TAU - 1e-9);
    let rings = || places.iter().filter_map(Place::ring);
    let mixed = rings().any(round) && !rings().all(round);
    if mixed {
        divided(places)?;
    }
    // All circles begin where the last of them does.
    if !mixed {
        let mut after: Option<Ring> = None;
        for ring in places.iter_mut().rev().filter_map(Place::ring_mut) {
            if let (Some(Ring { n, pieces, .. }), [Piece::Arc { frame, .. }]) = (&after, &mut ring.pieces[..])
                && let [Piece::Arc { frame: next, .. }] = pieces[..]
            {
                *frame = Frame::new(frame.o, frame.z, turn(*n, ring.n)?.dir(next.x));
            }
            after = Some(ring.clone());
        }
    }
    let mut last: Option<Ring> = None;
    // One that closes comes back to its first section.
    let mut again = places.first().filter(|_| closed).cloned();
    let count = places.len();
    for (i, place) in places.iter_mut().chain(again.as_mut()).enumerate() {
        let Place::Ring(ring) = place else { continue };
        let Some(was) = &last else {
            last = Some(ring.clone());
            continue;
        };
        if ring.pieces.len() != was.pieces.len() {
            return Err(needs("A loft between sections with different numbers of edges"));
        }
        let by = turn(was.n, ring.n)?;
        let shift = if round(ring) {
            if let (Piece::Arc { frame, .. }, Piece::Arc { frame: before, .. }) = (&ring.pieces[0], &was.pieces[0])
                && by.dir(before.x).dist(frame.x) > 1e-6
            {
                return Err(needs("A closed loft that comes back turned"));
            }
            0
        } else {
            nearest(was, ring, &by)?
        };
        if i == count && shift != 0 {
            return Err(needs("A closed loft that comes back turned"));
        }
        ring.pieces.rotate_left(shift);
        ring.labels.rotate_left(shift);
        for (a, b) in was.pieces.iter().zip(&ring.pieces) {
            match (a, b) {
                (Piece::Line(_), Piece::Line(_)) => {}
                (Piece::Arc { sweep: a, .. }, Piece::Arc { sweep: b, .. }) if (a - b).abs() < 1e-9 => {}
                (Piece::Arc { .. }, Piece::Arc { .. }) => {
                    return Err(needs("A loft between arcs of different angles"));
                }
                _ if mixed => {}
                _ => return Err(needs("A loft from an arc to a line")),
            }
        }
        last = Some(ring.clone());
    }
    Ok(())
}

/// How many corners further a section begins that turns the least from the one before it.
fn nearest(was: &Ring, ring: &Ring, by: &Frame) -> Result<usize> {
    let n = ring.pieces.len();
    let old: Vec<V3> = was.pieces.iter().map(|p| by.dir(p.at(0.0) - was.centre)).collect();
    let new: Vec<V3> = ring.pieces.iter().map(|p| p.at(0.0) - ring.centre).collect();
    let mut turns: Vec<(f64, usize)> = (0..n)
        .map(|k| {
            let pairs = || (0..n).map(|i| (old[i], new[(i + k) % n]));
            let along: f64 = pairs().map(|(a, b)| a.dot(b)).sum();
            let across: f64 = pairs().map(|(a, b)| a.cross(b).dot(ring.n)).sum();
            (across.atan2(along).abs(), k)
        })
        .collect();
    turns.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Measured was a square that turned by 30 degrees, for which the next corner is at 60.
    if turns.len() > 1 && turns[0].0 > 0.5 * turns[1].0 + 1e-6 {
        return Err(needs("A loft that turns this far between two sections"));
    }
    Ok(turns[0].1)
}

/// Divides the circles among sections with corners, at the corners.
fn divided(places: &mut [Place]) -> Result<()> {
    let other = || needs("A loft between a circle and anything but a regular polygon round the same axis");
    let is_round = |ring: &Ring| ring.pieces.len() == 1;
    let polygon = places.iter().filter_map(Place::ring).find(|r| !is_round(r)).cloned().ok_or_else(other)?;
    let n = polygon.pieces.len();
    // To a triangle the circle is not divided evenly.
    if !(4..=8).contains(&n) {
        return Err(needs("A loft between a circle and a polygon that does not have four to eight corners"));
    }
    let begin = polygon.pieces[0].at(0.0) - polygon.centre;
    let across = polygon.n.cross(begin);
    let corner = |i: usize| {
        let (s, c) = (TAU * i as f64 / n as f64).sin_cos();
        begin.unit() * c + across.unit() * s
    };
    for place in places {
        let Place::Ring(ring) = place else { continue };
        let off = ring.centre - polygon.centre;
        if ring.n.dist(polygon.n) > 1e-9 || (off - polygon.n * off.dot(polygon.n)).len() > 1e-6 {
            return Err(other());
        }
        match ring.pieces[..] {
            [Piece::Arc { frame, r, .. }] => {
                let part =
                    |i: usize| Piece::Arc { frame: Frame::new(frame.o, frame.z, corner(i)), r, sweep: TAU / n as f64 };
                ring.pieces = (0..n).map(part).collect();
                ring.labels.clear();
            }
            _ => {
                let size = ring.pieces[0].at(0.0).dist(ring.centre);
                let regular = ring.pieces.len() == n
                    && ring.pieces.iter().all(|p| {
                        let a = p.at(0.0) - ring.centre;
                        matches!(p, Piece::Line(_)) && (0..n).any(|i| a.dist(corner(i) * size) < 1e-6)
                    });
                if !regular {
                    return Err(other());
                }
            }
        }
    }
    Ok(())
}

/// Whether a direction is not the same length on the way from one corner to the next, as next to unequal corners.
fn bowed(places: &[Place], leave: [Leave; 2]) -> bool {
    let ends = leave.iter().zip([&places[0], &places[places.len() - 1]]);
    ends.into_iter().any(|(leave, place)| match (leave, place.ring()) {
        (Leave::Direction { angle, .. }, Some(ring)) if matches!(ring.pieces[0], Piece::Line(_)) => {
            let long = ring.corners().map(|out| (ring.n * angle.cos() + out * angle.abs().sin()).len());
            let (low, high) = long.fold((f64::MAX, 0.0_f64), |(low, high), l| (low.min(l), high.max(l)));
            high - low > 1e-9
        }
        _ => false,
    })
}

/// The curves of every section, those of one place with the same knots and weights. A quarter of an arc is in as
/// many pieces as `even` says, unless that is none, and lines are parabolas if they have to be `bowed`.
fn rows(places: &[Place], even: usize, bowed: bool) -> Vec<Row> {
    let all: Vec<&Ring> = places.iter().filter_map(Place::ring).collect();
    let count = all[0].pieces.len();
    // For each place in the row, an arc of it if it has one, and whether a line is there as well.
    let model: Vec<Option<(f64, usize)>> = (0..count)
        .map(|e| {
            let line = all.iter().any(|r| matches!(r.pieces[e], Piece::Line(_)));
            all.iter().find_map(|r| match r.pieces[e] {
                Piece::Arc { sweep, .. } => {
                    let quarter = if line { EVEN } else { even } as f64;
                    let parts = (sweep / (PI * 0.5) * quarter - 1e-9).ceil().max(1.0) as usize;
                    Some((sweep, parts))
                }
                Piece::Line(_) => None,
            })
        })
        .collect();
    let arc = |frame: &Frame, r: f64, (sweep, parts): (f64, usize)| {
        if parts == 1 {
            return NurbsCurve::arc(frame, r, 0.0, sweep);
        }
        let step = sweep / parts as f64;
        let mut out = NurbsCurve { degree: 2, knots: vec![0.0; 3], points: Vec::new(), weights: Vec::new() };
        for i in 0..parts {
            let part = NurbsCurve::arc(frame, r, step * i as f64, step);
            let from = usize::from(i > 0);
            out.points.extend(&part.points[from..]);
            out.weights.extend(&part.weights[from..]);
            out.knots.extend([(i + 1) as f64 / parts as f64; 2]);
        }
        out.knots.push(1.0);
        out
    };
    let curve = |piece: &Piece, model: &Option<(f64, usize)>| match (piece, model) {
        (Piece::Arc { frame, r, .. }, Some(how)) => arc(frame, *r, *how),
        (Piece::Line([a, b]), Some(how)) => {
            let like = arc(&Frame::WORLD, 1.0, *how);
            let last = like.points.len() - 1;
            NurbsCurve { points: (0..=last).map(|i| a.lerp(*b, i as f64 / last as f64)).collect(), ..like }
        }
        (piece, _) if bowed => NurbsCurve {
            degree: 2,
            knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            points: [0.0, 0.5, 1.0].map(|t| piece.at(t)).to_vec(),
            weights: vec![1.0; 3],
        },
        (piece, _) => NurbsCurve::line(piece.at(0.0), piece.at(1.0)),
    };
    let row = |ring: &Ring| -> Row { ring.pieces.iter().zip(&model).map(|(p, m)| curve(p, m)).collect() };
    let like = row(all[0]);
    let each = |place: &Place| match place {
        Place::Ring(ring) => row(ring),
        Place::Point { at, .. } => mapped(&like, |_| *at),
    };
    places.iter().map(each).collect()
}

/// The parameters of the sections: how far apart they are, by the mean of 14 points on every curve.
fn parameters(places: &[Place]) -> Vec<f64> {
    const POINTS: usize = 14;
    let count = places.iter().find_map(Place::ring).map_or(0, |r| r.pieces.len());
    let at = |place: &Place, e: usize, t: f64| match place {
        Place::Ring(ring) => ring.pieces[e].at(t),
        Place::Point { at, .. } => *at,
    };
    let mut out = vec![0.0];
    for pair in places.windows(2) {
        let spots = (0..count).flat_map(|e| (0..POINTS).map(move |k| (e, k as f64 / (POINTS - 1) as f64)));
        let chords: f64 = spots.map(|(e, t)| at(&pair[0], e, t).dist(at(&pair[1], e, t))).sum();
        out.push(out[out.len() - 1] + chords);
    }
    let whole = out[out.len() - 1];
    out.iter_mut().for_each(|u| *u /= whole);
    out
}

/// The rows of control points that the sides have on their way, with their degree and knots.
fn ruled_or_curved(
    places: &[Place],
    rows: Vec<Row>,
    leave: [Leave; 2],
    closed: bool,
) -> Result<(Vec<Row>, usize, Vec<f64>)> {
    let last = rows.len() - 1;
    let free = leave == [Leave::Free; 2];
    if last == 1 && free {
        return Ok((rows, 1, vec![0.0, 0.0, 1.0, 1.0]));
    }
    if closed && !free {
        return Err(impossible("A closed loft has no ends to set a condition for."));
    }
    allowed(places, leave)?;
    let us = if last == 1 { vec![0.0, 1.0] } else { parameters(places) };
    let wide = |i: usize| us[i + 1] - us[i];
    if (0..last).any(|i| wide(i) < 1e-9) {
        return Err(impossible("Two sections of the loft are in the same place."));
    }
    // How fast each section is gone through: as the parabola through it and its two neighbours does.
    let steps: Vec<Row> =
        (0..last).map(|i| sum(&[(1.0 / wide(i), &rows[i + 1]), (-1.0 / wide(i), &rows[i])])).collect();
    let between = |i: usize, j: usize| {
        let both = wide(i) + wide(j);
        sum(&[(wide(j) / both, &steps[i]), (wide(i) / both, &steps[j])])
    };
    let mut speeds: Vec<Row> = Vec::with_capacity(rows.len());
    if last > 1 {
        let round = between(last - 1, 0);
        let inner: Vec<Row> = (1..last).map(|i| between(i - 1, i)).collect();
        speeds.push(if closed { round.clone() } else { sum(&[(2.0, &steps[0]), (-1.0, &inner[0])]) });
        let end = if closed { round } else { sum(&[(2.0, &steps[last - 1]), (-1.0, &inner[last - 2])]) };
        speeds.extend(inner);
        speeds.push(end);
    } else {
        speeds = vec![steps[0].clone(), steps[0].clone()];
    }
    if !free || last > 1 && places.iter().any(|p| p.ring().is_none()) {
        conditions(places, &rows, &us, leave, &mut speeds)?;
    }
    let mut out = vec![rows[0].clone()];
    let mut knots = vec![0.0; 4];
    for i in 0..=last {
        if i > 0 {
            out.push(sum(&[(1.0, &rows[i]), (-wide(i - 1) / 3.0, &speeds[i])]));
        }
        if i < last {
            out.push(sum(&[(1.0, &rows[i]), (wide(i) / 3.0, &speeds[i])]));
        }
        if i > 0 && i < last {
            knots.extend([us[i]; 2]);
        }
    }
    out.push(rows[last].clone());
    knots.extend([1.0; 4]);
    Ok((out, 3, knots))
}

/// Refuses what nobody has measured.
fn allowed(places: &[Place], leave: [Leave; 2]) -> Result<()> {
    let last = places.len() - 1;
    for (condition, place) in leave.iter().zip([&places[0], &places[last]]) {
        let weight = match (condition, place) {
            (Leave::Free, _) => continue,
            (Leave::Direction { .. }, Place::Point { .. }) => {
                return Err(impossible("A loft has no direction at a point, only at a section."));
            }
            (Leave::Level { .. }, Place::Ring(_)) => {
                return Err(impossible("Only a loft that ends in a point can be level there."));
            }
            (Leave::Direction { weight, .. } | Leave::Level { weight }, _) => weight,
        };
        if *weight <= 0.0 {
            return Err(impossible("The weight of an end condition has to be above zero."));
        }
    }
    let rings: Vec<&Ring> = places.iter().filter_map(Place::ring).collect();
    let round = rings.iter().all(|r| r.pieces.len() == 1);
    let straight = rings.iter().all(|r| r.pieces.iter().all(|p| matches!(p, Piece::Line(_))));
    if places.len() > 2 && !round && !straight {
        return Err(needs("A loft through three sections or more with both lines and arcs"));
    }
    let point = rings.len() < places.len();
    if round && point && places.len() > 3 {
        return Err(needs("A loft to a point through three circles or more"));
    }
    let direction = leave.iter().any(|l| matches!(l, Leave::Direction { .. }));
    let ends = places.iter().map(|p| match p {
        Place::Ring(ring) => ring.centre,
        Place::Point { at, .. } => *at,
    });
    let off = |at: V3| (at - rings[0].centre).cross(rings[0].n).len() > 1e-6;
    if round && (direction || point && places.len() > 2) && ends.into_iter().any(off) {
        return Err(needs(if direction {
            "A direction on a loft of circles that are not round one axis"
        } else {
            "A loft through three sections to a point, of circles that are not round one axis"
        }));
    }
    if leave == [Leave::Free; 2] {
        return Ok(());
    }
    if places.len() > 3 {
        return Err(needs("An end condition on a loft through four sections or more"));
    }
    if places.len() == 3 && !leave.contains(&Leave::Free) {
        return Err(needs("An end condition at both ends of a loft through three sections"));
    }
    if (places.len() > 2 || !leave.contains(&Leave::Free)) && bowed(places, leave) {
        return Err(needs(
            "A direction with three sections, or at both ends, of a loft whose corners are not all alike",
        ));
    }
    if direction && point {
        return Err(needs("A loft to a point with a direction at its other end"));
    }
    if rings.iter().any(|r| r.n.dist(rings[0].n) > 1e-9) {
        return Err(needs("An end condition on a loft between planes that are not parallel"));
    }
    let tilted = |p: &Place| matches!(p, Place::Point { normal, .. } if normal.cross(rings[0].n).len() > 1e-9);
    if places.iter().any(tilted) {
        return Err(needs("A loft that is level at a point whose sketch is not parallel to its section"));
    }
    if !round && !straight {
        return Err(needs("An end condition on a loft of sections with both lines and arcs"));
    }
    for condition in leave {
        if let Leave::Direction { angle, .. } = condition {
            let angle = angle.abs().to_degrees();
            if angle > 180.0 - 1e-6 {
                return Err(impossible("The angle of a loft's direction has to be below 180 degrees."));
            }
            if straight && angle > 90.0 + 1e-6 {
                return Err(needs("A direction above 90 degrees on a loft of polygons"));
            }
            if places.len() == 3 && angle > 80.0 + 1e-6 && (angle - 90.0).abs() > 1e-6 {
                return Err(needs(
                    "A loft through three sections with a direction between 80 and 90 degrees, or above",
                ));
            }
        }
    }
    Ok(())
}

/// The points of a section that Fusion works out the speeds at: the corners, or the quarters of a circle.
fn spots(row: &Row) -> Vec<V3> {
    match &row[..] {
        [circle] => (0..QUARTERS).map(|q| circle.points[q * (circle.points.len() - 1) / QUARTERS]).collect(),
        sides => sides.iter().map(|side| side.points[0]).collect(),
    }
}

/// What is between those points: evenly along a line, and on a circle a cubic for every quarter, with
/// these slopes at its ends.
fn spread(like: &Row, values: &[V3], slopes: &[V3]) -> Row {
    let n = values.len();
    let [circle] = &like[..] else {
        let line = |(i, side): (usize, &NurbsCurve)| {
            let last = side.points.len() - 1;
            let point = |k: usize| values[i].lerp(values[(i + 1) % n], k as f64 / last as f64);
            NurbsCurve { points: (0..=last).map(point).collect(), ..side.clone() }
        };
        return like.iter().enumerate().map(line).collect();
    };
    let cubic = |q: usize, t: f64| {
        let next = (q + 1) % n;
        let (a, b, c, d) = (values[q], slopes[q], values[next], slopes[next]);
        let (square, cube) = ((c - a) * 3.0 - b * 2.0 - d, (a - c) * 2.0 + b + d);
        (a + (b + (square + cube * t) * t) * t, square * 2.0 + cube * (6.0 * t))
    };
    vec![NurbsCurve { points: pieced(circle.points.len(), cubic), ..circle.clone() }]
}

/// The control points round a circle of what has this value and second derivative in a quarter.
fn pieced(points: usize, at: impl Fn(usize, f64) -> (V3, V3)) -> Vec<V3> {
    let count = points / 2;
    let step = QUARTERS as f64 / count as f64;
    // Between two pieces it is halfway between their middle points, which makes it smooth there.
    let middle = |i: usize| {
        let t = (i as f64 + 0.5) * step;
        let (value, bend) = at(t as usize, t.fract());
        value - bend * (step * step / 8.0)
    };
    let point = |i: usize| match i % 2 {
        0 => (middle((i / 2 + count - 1) % count) + middle(i / 2 % count)) * 0.5,
        _ => middle(i / 2),
    };
    (0..points).map(point).collect()
}

/// The steps from a circle to a point as Fusion has them where the loft is level there: not quite round,
/// but a quintic for every quarter, with the value and two derivatives of the circle at its ends.
fn unround(steps: &Row) -> Row {
    let [circle] = &steps[..] else { return steps.clone() };
    const H: f64 = PI * 0.5;
    // From 1 to 0 as the cosine goes, by the powers of the part of the quarter.
    const COSINE: [f64; 6] = [
        1.0,
        0.0,
        -0.5 * H * H,
        1.5 * H * H + 4.0 * H - 10.0,
        -1.5 * H * H - 7.0 * H + 15.0,
        0.5 * H * H + 3.0 * H - 6.0,
    ];
    // Only what it is beside the cosine is in pieces, so the circle itself stays exact.
    let beside = |t: f64| {
        let round = (H * t).cos();
        let value = COSINE.iter().rev().fold(0.0, |sum, k| sum * t + k);
        let bend = (2..6).rev().fold(0.0, |sum, i| sum * t + COSINE[i] * (i * (i - 1)) as f64);
        (value - round, bend + H * H * round)
    };
    let at = spots(steps);
    let middle = at.iter().fold(V3::ZERO, |sum, p| sum + *p) * (1.0 / QUARTERS as f64);
    let off = pieced(circle.points.len(), |q, t| {
        let (from, to) = (at[q] - middle, at[(q + 1) % QUARTERS] - middle);
        let (a, b) = (beside(t), beside(1.0 - t));
        (from * a.0 + to * b.0, from * a.1 + to * b.1)
    });
    let points = circle.points.iter().zip(off).map(|(p, off)| *p + off);
    vec![NurbsCurve { points: points.collect(), ..circle.clone() }]
}

/// Sets how the sides leave the first section and come to the last, and what follows from that.
fn conditions(places: &[Place], rows: &[Row], us: &[f64], leave: [Leave; 2], speeds: &mut [Row]) -> Result<()> {
    let last = rows.len() - 1;
    let whole = sum(&[(1.0, &rows[last]), (-1.0, &rows[0])]);
    let step = |end: usize| {
        let (i, wide) = if end == 0 { (0, us[1]) } else { (last - 1, 1.0 - us[last - 1]) };
        sum(&[(1.0 / wide, &rows[i + 1]), (-1.0 / wide, &rows[i])])
    };
    let steps = [step(0), step(1)];
    let given = |end: usize| {
        let (i, next) = if end == 0 { (0, 1) } else { (last, last - 1) };
        match (leave[end], &places[i]) {
            (Leave::Direction { angle, weight }, Place::Ring(ring)) => {
                let far = |p: &Place| p.ring().map_or(0.0, |r| r.balance().dist(ring.balance()));
                Some(aimed(ring, &rows[i], angle.abs(), weight * far(&places[next])))
            }
            (Leave::Level { weight }, Place::Point { at, normal }) => {
                let flat = |d: V3| d - *normal * d.dot(*normal);
                let step = unround(&sum(&[(1.0, &rows[i.max(next)]), (-1.0, &rows[i.min(next)])]));
                // From a circle it comes as if the point were over the middle.
                Some(match places[next].ring() {
                    Some(ring) if ring.pieces.len() == 1 => {
                        let off = (*at - ring.centre) * if end == 0 { -1.0 } else { 1.0 };
                        mapped(&step, |d| flat(d - off) * weight)
                    }
                    _ => mapped(&step, |d| flat(d) * (2.0 * weight)),
                })
            }
            _ => None,
        }
    };
    let ways = [given(0), given(1)];
    let point = places.iter().any(|p| p.ring().is_none());
    // A speed that is not given turns with the circle as far as a step between sections does. What it has
    // more than that goes from quarter to quarter by itself.
    let loose = |step: &Row, values: Vec<V3>| {
        let steps = spots(step);
        let more: Vec<V3> = values.iter().zip(&steps).map(|(value, step)| *value - *step).collect();
        let n = more.len();
        let across = |all: &[V3], i: usize| all[(i + 1) % n] - all[(i + n - 1) % n];
        let slope = |i: usize| {
            let more = match (point, i) {
                (false, _) => across(&more, i) * 0.5,
                // To a point that turns as well, but not where the circle begins.
                (true, 0) => V3::ZERO,
                (true, _) => across(&more, i) * (PI * 0.25),
            };
            across(&steps, i) * (PI * 0.25) + more
        };
        let slopes: Vec<V3> = (0..n).map(slope).collect();
        spread(step, &values, &slopes)
    };
    if last > 1 {
        let mut inner = spots(&speeds[1]);
        for (end, way) in ways.iter().enumerate() {
            let (i, near) = if end == 0 { (0, 1.0 - us[1]) } else { (last, us[1]) };
            let Some(way) = way.as_ref().filter(|_| !matches!(leave[end], Leave::Level { .. })) else { continue };
            let upright = matches!(leave[end], Leave::Direction { angle, .. } if (angle.abs() - PI * 0.5).abs() < 1e-7);
            let (way, was) = (spots(way), spots(&speeds[i]));
            let ends = spots(&whole);
            for (k, inner) in inner.iter_mut().enumerate() {
                let part = share(way[k], was[k], ends[k], |_| f64::from(upright));
                *inner = *inner - (way[k] * part - was[k]) * (near * near);
            }
        }
        speeds[1] = loose(&whole, inner);
        for (i, step) in [(0, &steps[0]), (last, &steps[1])] {
            speeds[i] = loose(step, spots(&speeds[i]));
        }
    }
    for (end, way) in ways.iter().enumerate() {
        let Some(way) = way else { continue };
        let (i, other) = if end == 0 { (0, last) } else { (last, 0) };
        speeds[i] = way.clone();
        if last > 1 || ways[1 - end].is_some() {
            continue;
        }
        speeds[other] = if matches!(leave[end], Leave::Level { .. }) {
            sum(&[(2.0, &unround(&whole)), (-1.0, way)])
        } else {
            let bent = |x: f64| (1.0 - 5.0 * x).clamp(0.0, 1.0);
            let rest = |(way, step): (V3, V3)| step * 2.0 - way * share(way, step, step, bent);
            loose(&whole, spots(way).into_iter().zip(spots(&whole)).map(rest).collect())
        };
    }
    Ok(())
}

/// How much of the speed that is given at a corner of one end the rest of the loft takes up, by the speed it
/// would have there by itself and the way to its other end.
fn share(way: V3, own: V3, whole: V3, bent: impl Fn(f64) -> f64) -> f64 {
    let (x, far) = (way.dot(own) / way.dot(way), whole.len() / way.len());
    let share = x + (1.0 - x) * bent(x);
    if far < 1.0 { share + (1.0 - share) * (1.0 - far) } else { share }
}

/// Along the normal of a section and away from it, by an angle, and this long.
fn aimed(ring: &Ring, row: &Row, angle: f64, long: f64) -> Row {
    let (sin, cos) = angle.sin_cos();
    if let [Piece::Arc { r, .. }] = ring.pieces[..] {
        let out: Vec<V3> = spots(row).into_iter().map(|p| (p - ring.centre) * (sin / r)).collect();
        let values: Vec<V3> = out.iter().map(|out| (ring.n * cos + *out) * long).collect();
        let slopes: Vec<V3> = out.iter().map(|out| ring.n.cross(*out) * (long * PI * 0.5)).collect();
        return spread(row, &values, &slopes);
    }
    // Between two corners both this way and what makes it `long` at the corners go evenly, so what it comes to does not.
    let ways: Vec<V3> = ring.corners().map(|out| ring.n * cos + out * sin).collect();
    let n = ways.len();
    let mut out = spread(row, &ways.iter().map(|way| way.unit() * long).collect::<Vec<_>>(), &[]);
    for (i, side) in out.iter_mut().enumerate() {
        let (a, b) = (ways[i], ways[(i + 1) % n]);
        if let [_, middle, _] = &mut side.points[..] {
            *middle = (b * (long / a.len()) + a * (long / b.len())) * 0.5;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brep::Edge;
    use crate::{Brep, Registry, Solid, Ways, sew};

    fn named(curves: impl IntoIterator<Item = Curve>) -> Loop<Curve> {
        curves.into_iter().enumerate().map(|(i, c)| (c, format!("side:{i}").into())).collect()
    }

    fn at(z: f64) -> Frame {
        Frame::translation(v3(0.0, 0.0, z))
    }

    /// A circle, by its height, radius and middle.
    fn rnd(z: f64, r: f64, x: f64, y: f64) -> Section {
        Section::Region { plane: at(z), outline: named([Curve::circle(v2(x, y), r)]) }
    }

    fn poly(plane: Frame, corners: &[(f64, f64)]) -> Section {
        let n = corners.len();
        let p = |i: usize| v2(corners[i % n].0, corners[i % n].1);
        Section::Region { plane, outline: named((0..n).map(|i| Curve::Line { a: p(i), b: p(i + 1) })) }
    }

    fn rec(z: f64, a: f64, b: f64, x: f64, y: f64) -> Section {
        poly(at(z), &[(x - a, y - b), (x + a, y - b), (x + a, y + b), (x - a, y + b)])
    }

    fn sq(z: f64, a: f64) -> Section {
        rec(z, a, a, 0.0, 0.0)
    }

    fn ngon(z: f64, n: usize, r: f64) -> Section {
        let corner = |i: usize| {
            let (s, c) = ((2 * i + 1) as f64 * PI / n as f64).sin_cos();
            (r * c, r * s)
        };
        poly(at(z), &(0..n).map(corner).collect::<Vec<_>>())
    }

    fn tip(z: f64, x: f64, y: f64) -> Section {
        Section::Point { at: v3(x, y, z), normal: V3::Z }
    }

    /// Upright, round the z axis at 3 from it.
    fn round_z(angle: f64) -> Frame {
        let (s, c) = angle.to_radians().sin_cos();
        Frame { o: v3(3.0 * c, 3.0 * s, 0.0), x: v3(c, s, 0.0), y: V3::Z, z: v3(s, -c, 0.0) }
    }

    fn dir(angle: f64, weight: f64) -> Leave {
        Leave::Direction { angle: angle.to_radians(), weight }
    }

    fn try_solid(sections: &[Section], leave: [Leave; 2], closed: bool) -> Result<Solid> {
        let ends = Ends {
            start: "start".into(),
            end: "end".into(),
            ranks: [-1, 1],
            ways: Ways::RANKS,
            up: V3::ZERO,
            unknown: [false; 3],
        };
        let (patches, caps) = loft(sections, leave, closed, &ends)?;
        sew(&mut Registry::default(), &patches, &caps)
    }

    fn kinds(b: &Brep) -> String {
        let mut list: Vec<&str> = (0..b.faces.len()).map(|f| b.surface(f).kind()).collect();
        list.extend(b.edges.iter().map(Edge::kind));
        list.sort_unstable();
        let runs = list.chunk_by(|a, b| a == b).map(|run| format!("{} {}", run.len(), run[0]));
        runs.collect::<Vec<_>>().join(", ")
    }

    /// Every loft that was made in Fusion 2707.1.38: its volume, area, faces and edges.
    #[test]
    fn lofts_are_fusions() {
        const F: Leave = Leave::Free;
        let level = |weight: f64| [F, Leave::Level { weight }];
        let square = |angle: f64, a: f64| poly(round_z(angle), &[(-a, -a), (a, -a), (a, a), (-a, a)]);
        let ring =
            |angle: f64| Section::Region { plane: round_z(angle), outline: named([Curve::circle(v2(0.0, 0.0), 0.5)]) };
        let turned = |z: f64, a: f64, by: f64| {
            let plane = Frame { o: v3(0.0, 0.0, z), ..Frame::rotation(V3::ZERO, V3::Z, by) };
            poly(plane, &[(-a, -a), (a, -a), (a, a), (-a, a)])
        };
        let two = || vec![rnd(0.0, 2.0, 0.0, 0.0), rnd(4.0, 1.0, 0.0, 0.0)];
        let three = |z: f64| vec![rnd(0.0, 2.0, 0.0, 0.0), rnd(z, 1.0, 0.0, 0.0), rnd(6.0, 1.5, 0.0, 0.0)];
        let flat = "12 Line3D, 6 Plane";
        let tube = "2 Circle3D, 1 NurbsCurve3D, 1 NurbsSurface, 2 Plane";
        let dome = "1 Circle3D, 1 NurbsCurve3D, 1 NurbsSurface, 1 Plane";
        let bent = "8 Line3D, 4 NurbsCurve3D, 4 NurbsSurface, 2 Plane";
        let roof = "4 Line3D, 4 NurbsCurve3D, 4 NurbsSurface, 1 Plane";
        let free = [F, F];
        let cases = [
            ("sq_sq", vec![sq(0.0, 2.0), sq(3.0, 1.0)], free, 28.0, 57.947332, flat),
            ("sq_shift", vec![sq(0.0, 2.0), rec(3.0, 1.0, 1.0, 1.0, 0.5)], free, 28.0, 59.003104, flat),
            (
                "rnd_rnd",
                vec![rnd(0.0, 2.0, 0.0, 0.0), rnd(3.0, 1.0, 0.0, 0.0)],
                free,
                21.9911486,
                45.511728,
                "2 Circle3D, 1 Cone, 2 Plane",
            ),
            // Fusion calls this side an `EllipticalCone`, and gives it no seam.
            (
                "rnd_shift",
                vec![rnd(0.0, 2.0, 0.0, 0.0), rnd(3.0, 1.0, 1.0, 0.0)],
                free,
                21.9911486,
                46.175947,
                "2 Circle3D, 1 Line3D, 1 NurbsSurface, 2 Plane",
            ),
            (
                "rnd_same",
                vec![rnd(0.0, 1.0, 0.0, 0.0), rnd(3.0, 1.0, 0.0, 0.0)],
                free,
                9.4247780,
                25.132741,
                "2 Circle3D, 1 Cylinder, 2 Plane",
            ),
            (
                "sq_turn30",
                vec![sq(0.0, 2.0), turned(3.0, 2.0, PI / 6.0)],
                free,
                45.8564065,
                79.868971,
                "12 Line3D, 4 NurbsSurface, 2 Plane",
            ),
            (
                "sq_rnd",
                vec![sq(0.0, 2.0), rnd(3.0, 1.0, 0.0, 0.0)],
                free,
                26.3441232,
                54.551393,
                "4 Arc3D, 8 Line3D, 4 NurbsSurface, 2 Plane",
            ),
            ("sq_point", vec![sq(0.0, 2.0), tip(3.0, 0.0, 0.0)], free, 16.0, 44.844410, "8 Line3D, 5 Plane"),
            ("s_pt_off", vec![sq(0.0, 2.0), tip(4.0, 1.0, 0.5)], free, 21.3333333, 52.224196, "8 Line3D, 5 Plane"),
            ("sq3", vec![sq(0.0, 2.0), sq(3.0, 1.0), sq(6.0, 1.5)], free, 39.1177990, 88.135781, bent),
            ("rnd3", three(3.0), free, 30.7426115, 69.222381, tube),
            ("rnd3_uneven", three(1.0), free, 16.7648681, 58.043989, tube),
            ("sq4", vec![sq(0.0, 2.0), sq(2.0, 1.0), sq(4.0, 1.5), sq(7.0, 1.0)], free, 50.4568908, 99.181275, bent),
            (
                "f4",
                vec![
                    rnd(0.0, 2.0, 0.0, 0.0),
                    rnd(2.0, 1.0, 0.0, 0.0),
                    rnd(5.0, 1.5, 0.0, 0.0),
                    rnd(9.0, 1.0, 0.0, 0.0),
                ],
                free,
                50.1141423,
                93.391186,
                tube,
            ),
            (
                "rec",
                vec![rec(0.0, 2.0, 1.0, 0.0, 0.0), rec(3.0, 1.0, 0.8, 0.0, 0.0), rec(6.0, 1.5, 0.3, 0.0, 0.0)],
                free,
                22.9454003,
                58.891898,
                bent,
            ),
            (
                "rec_shift",
                vec![rec(0.0, 2.0, 1.0, 0.0, 0.0), rec(3.0, 1.0, 0.8, 1.0, 0.5), rec(6.0, 1.5, 0.3, 0.5, 0.0)],
                free,
                22.9185916,
                60.211480,
                "8 Line3D, 4 NurbsCurve3D, 3 NurbsSurface, 3 Plane",
            ),
            (
                "tri",
                vec![ngon(0.0, 3, 2.0), ngon(3.0, 3, 1.0), ngon(6.0, 3, 1.5)],
                free,
                12.7211342,
                47.615313,
                "6 Line3D, 3 NurbsCurve3D, 3 NurbsSurface, 2 Plane",
            ),
            (
                "dodec",
                vec![ngon(0.0, 12, 2.0), ngon(3.0, 12, 1.0), ngon(6.0, 12, 1.5)],
                free,
                29.3589886,
                67.615892,
                "24 Line3D, 12 NurbsCurve3D, 12 NurbsSurface, 2 Plane",
            ),
            (
                "rnd_shift3",
                vec![rnd(0.0, 2.0, 0.0, 0.0), rnd(3.0, 1.0, 1.0, 0.0), rnd(6.0, 1.5, 0.0, 1.0)],
                free,
                30.7957706,
                71.428509,
                tube,
            ),
            (
                // Fusion says 56.3030806, which is not what is within its own surfaces.
                "sq5",
                vec![sq(0.0, 2.0), sq(1.0, 1.0), sq(4.0, 1.5), sq(5.0, 1.0), sq(9.0, 2.0)],
                free,
                56.2935421,
                130.667434,
                bent,
            ),
            (
                "sq_xy",
                vec![sq(0.0, 2.0), rec(3.0, 1.0, 1.0, 1.0, 0.5), sq(6.0, 1.5)],
                free,
                39.1330760,
                90.666306,
                bent,
            ),
            (
                "q2",
                vec![ring(0.0), ring(90.0)],
                free,
                2.3561945,
                13.031390,
                "2 Circle3D, 1 Line3D, 1 NurbsSurface, 2 Plane",
            ),
            ("q3", vec![ring(0.0), ring(60.0), ring(120.0)], free, 4.7612233, 20.814897, tube),
            (
                "q3s",
                vec![square(0.0, 0.5), square(60.0, 0.5), square(120.0, 0.5)],
                free,
                6.0621778,
                26.501521,
                "8 Line3D, 4 NurbsCurve3D, 2 NurbsSurface, 4 Plane",
            ),
            ("dir 0", two(), [dir(0.0, 1.0), F], 35.7917625, 58.854271, tube),
            ("dir 90", two(), [dir(90.0, 1.0), F], 60.8667020, 82.033294, tube),
            ("dir 90 w2", two(), [dir(90.0, 2.0), F], 105.0151319, 122.563599, tube),
            ("dir 15", two(), [dir(15.0, 1.0), F], 42.2393529, 63.367694, tube),
            ("dir -30", two(), [dir(-30.0, 1.0), F], 46.7108734, 66.845950, tube),
            ("dir 30 w2", two(), [dir(30.0, 2.0), F], 65.8804512, 81.593984, tube),
            ("dir 60 w.5", two(), [dir(60.0, 0.5), F], 39.5373835, 62.365245, tube),
            ("dir 75", two(), [dir(75.0, 1.0), F], 59.9494003, 79.480584, tube),
            ("dir 120", two(), [dir(120.0, 1.0), F], 51.7291605, 79.628475, tube),
            ("end 0", two(), [F, dir(0.0, 1.0)], 23.6580524, 50.950519, tube),
            ("end 60", two(), [F, dir(60.0, 1.0)], 19.0661776, 47.861466, tube),
            ("end 90", two(), [F, dir(90.0, 1.0)], 13.1179687, 43.442284, tube),
            ("both 60", two(), [dir(60.0, 1.0); 2], 32.0157595, 58.657223, tube),
            ("both 90", two(), [dir(90.0, 1.0); 2], 32.1636862, 60.498284, tube),
            ("sq dir 90", vec![sq(0.0, 2.0), sq(4.0, 1.0)], [dir(90.0, 1.0), F], 65.7359115, 93.446490, bent),
            ("sq dir 60", vec![sq(0.0, 2.0), sq(4.0, 1.0)], [dir(60.0, 1.0), F], 62.5136379, 88.718269, bent),
            ("sq both", vec![sq(0.0, 2.0), sq(4.0, 1.0)], [dir(90.0, 1.0); 2], 39.6668508, 74.097987, bent),
            (
                "rec dir",
                vec![rec(0.0, 2.0, 1.0, 0.0, 0.0), rec(4.0, 1.0, 0.8, 0.0, 0.0)],
                [dir(90.0, 1.0), F],
                45.1403636,
                72.147503,
                bent,
            ),
            (
                "tri dir",
                vec![ngon(0.0, 3, 2.0), ngon(4.0, 3, 1.0)],
                [dir(90.0, 1.0), F],
                25.9807621,
                55.280607,
                "6 Line3D, 3 NurbsCurve3D, 3 NurbsSurface, 2 Plane",
            ),
            ("dome", vec![rnd(0.0, 2.0, 0.0, 0.0), tip(4.0, 0.0, 0.0)], level(1.0), 25.1332121, 48.743516, dome),
            ("dome w2", vec![rnd(0.0, 2.0, 0.0, 0.0), tip(4.0, 0.0, 0.0)], level(2.0), 36.8600085, 58.527787, dome),
            ("dome off", vec![rnd(0.0, 2.0, 0.0, 0.0), tip(4.0, 1.0, 0.0)], level(1.0), 25.1332121, 49.171920, dome),
            ("roof", vec![sq(0.0, 2.0), tip(4.0, 0.0, 0.0)], level(1.0), 46.9333333, 74.521442, roof),
            ("roof w2", vec![sq(0.0, 2.0), tip(4.0, 0.0, 0.0)], level(2.0), 89.6, 108.750979, roof),
            ("roof off", vec![sq(0.0, 2.0), tip(4.0, 1.0, 0.5)], level(1.0), 46.9333333, 74.847607, roof),
            (
                "roof rec",
                vec![rec(0.0, 2.0, 1.0, 0.0, 0.0), tip(4.0, 0.0, 0.0)],
                level(1.0),
                23.4666667,
                50.111399,
                roof,
            ),
            (
                "roof hex",
                vec![ngon(0.0, 6, 2.0), tip(4.0, 0.0, 0.0)],
                level(1.0),
                30.4840942,
                53.473983,
                "6 Line3D, 6 NurbsCurve3D, 6 NurbsSurface, 1 Plane",
            ),
            (
                "three to a point",
                vec![sq(0.0, 2.0), sq(2.0, 1.5), tip(4.0, 0.0, 0.0)],
                free,
                33.8231132,
                62.547007,
                roof,
            ),
            (
                "round to a point",
                vec![rnd(0.0, 2.0, 0.0, 0.0), rnd(2.0, 1.5, 0.0, 0.0), tip(4.0, 0.0, 0.0)],
                free,
                26.5415220,
                49.056207,
                dome,
            ),
            (
                "and level",
                vec![rnd(0.0, 2.0, 0.0, 0.0), rnd(2.0, 1.5, 0.0, 0.0), tip(4.0, 0.0, 0.0)],
                level(1.0),
                26.6689136,
                49.313251,
                dome,
            ),
            ("three 0", three(3.0), [dir(0.0, 1.0), F], 34.0888202, 71.104409, tube),
            ("three 0 w3", three(3.0), [dir(0.0, 3.0), F], 37.0476574, 73.153797, tube),
            ("three 60", three(3.0), [dir(60.0, 1.0), F], 35.9023429, 73.040860, tube),
            ("three 80", three(3.0), [dir(80.0, 1.0), F], 35.5076536, 73.190491, tube),
            ("three 90", three(3.0), [dir(90.0, 1.0), F], 36.2171134, 73.752144, tube),
            ("three 90 w2", three(3.0), [dir(90.0, 2.0), F], 41.1266752, 79.517970, tube),
            ("uneven 60", three(2.0), [dir(60.0, 1.0), F], 26.8452058, 66.277024, tube),
            ("uneven 90", three(2.0), [dir(90.0, 1.0), F], 26.3734316, 65.812952, tube),
            ("uneven end", three(2.0), [F, dir(90.0, 1.0)], 23.0673152, 64.515239, tube),
        ];
        let check = |name: &str, solid: Result<Solid>, volume: f64, area: f64, wanted: &str| -> String {
            let b = match solid {
                Ok(solid) => Brep::of(&solid),
                Err(e) => return format!("{name}: {e}\n"),
            };
            // Fusion's integral of the area of a round free-form side is off by up to 1 in 5500, and its sides are
            // not quite round.
            let near = if wanted.contains("Nurbs") && (wanted.contains("Circle") || wanted.contains("Arc")) {
                2e-4
            } else {
                1e-6
            };
            if (b.volume / volume - 1.0).abs() > near || (b.area / area - 1.0).abs() > near || kinds(&b) != wanted {
                let (v, a) = (b.volume / volume - 1.0, b.area / area - 1.0);
                return format!("{name}: {} {v:.1e}, {} {a:.1e}, {}\n", b.volume, b.area, kinds(&b));
            }
            String::new()
        };
        // One after another they take most of a minute.
        let mut wrong: String = std::thread::scope(|scope| {
            let some = |i: usize| {
                let some = cases.iter().skip(i).step_by(6);
                some.map(|(name, sections, leave, volume, area, wanted)| {
                    check(name, try_solid(sections, *leave, false), *volume, *area, wanted)
                })
                .collect::<String>()
            };
            let running: Vec<_> = (0..6).map(|i| scope.spawn(move || some(i))).collect();
            running.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let round = |sizes: &[f64]| {
            let step = 360.0 / sizes.len() as f64;
            let sections: Vec<Section> = sizes.iter().enumerate().map(|(i, a)| square(step * i as f64, *a)).collect();
            try_solid(&sections, free, true)
        };
        let hoop = "2 Line3D, 4 NurbsCurve3D, 2 NurbsSurface, 2 Plane";
        wrong += &check("closed 3", round(&[0.5; 3]), 12.2759101, 57.202071, hoop);
        wrong += &check("closed 4", round(&[0.5; 4]), 16.4, 68.470399, hoop);
        wrong += &check(
            "closed uneven",
            round(&[0.5, 0.7, 0.5, 0.4]),
            18.6279159,
            71.935361,
            "4 Line3D, 4 NurbsCurve3D, 4 NurbsSurface",
        );
        assert!(wrong.is_empty(), "\n{wrong}");
    }

    /// Fusion's domes are up to 1.5e-4 cm beside round ones, which the tolerances above would hide.
    #[test]
    fn a_dome_is_not_quite_round() {
        let base = || rnd(0.0, 2.0, 0.0, 0.0);
        let domes = [
            (vec![base(), tip(4.0, 0.0, 0.0)], 0.5, 20.52609780475356),
            (vec![base(), tip(4.0, 1.0, 0.0)], 1.0, 25.133212087489717),
            (vec![base(), tip(4.0, 0.0, 0.0)], 2.0, 36.86000850168214),
            (vec![base(), rnd(2.0, 1.5, 0.0, 0.0), tip(4.0, 0.0, 0.0)], 1.0, 26.66891357991092),
        ];
        for (sections, weight, wanted) in domes {
            let solid = try_solid(&sections, [Leave::Free, Leave::Level { weight }], false).unwrap();
            let volume = Brep::of(&solid).volume;
            assert!((volume / wanted - 1.0).abs() < 1e-8, "{volume}, wanted {wanted}");
        }
    }

    /// Where a dome comes back close above itself.
    #[test]
    fn a_flat_dome_has_all_its_facets() {
        let flats = [(2.0, 0.1), (2.0, 0.2), (15.0, 1.3)];
        std::thread::scope(|scope| {
            for (r, h) in flats {
                scope.spawn(move || {
                    let level = [Leave::Free, Leave::Level { weight: 3.0 }];
                    let b = Brep::of(&try_solid(&[rnd(0.0, r, 0.0, 0.0), tip(h, 0.0, 0.0)], level, false).unwrap());
                    assert!(b.bounds.min.z.abs() < 1e-9 && (b.bounds.max.z - h).abs() < 1e-9, "{:?}", b.bounds);
                    // The facets are inside, as far as those of a round face.
                    let mesh = b.solid.facet_volume();
                    assert!(mesh < b.volume && mesh > 0.99 * b.volume, "{mesh} of {}", b.volume);
                });
            }
        });
    }

    /// On a thin side the nearest point of its surface can be on the other wall, and two sides that are level with
    /// one another meet everywhere. Beside an integral over the surfaces alone.
    #[test]
    fn a_thin_loft_has_the_volume_of_its_surfaces() {
        let turned = |i: usize, n: usize, r: f64| {
            let (s, c) = (TAU * i as f64 / n as f64).sin_cos();
            Frame { o: v3(r * c, r * s, 0.0), x: v3(c, s, 0.0), y: -V3::Z, z: v3(-s, c, 0.0) }
        };
        // Rings, by how far each section is from the middle and how large it is.
        type Pairs = &'static [(f64, f64)];
        let rings: [(Pairs, Pairs); 4] = [
            (&[(54.6, 0.41), (48.1, 0.18), (50.1, 0.21), (53.4, 1.93), (44.4, 0.15), (57.0, 1.84)], &[]),
            (&[(226.2, 0.11), (223.8, 0.91), (207.5, 0.22)], &[]),
            (&[(154.0, 0.8), (158.7, 2.5), (108.8, 4.6), (157.4, 0.36)], &[(1.0, 0.0), (0.64, 0.8), (-0.13, 0.58)]),
            (
                &[(100.7, 0.6), (120.4, 0.11), (138.7, 0.17), (133.8, 0.44), (98.8, 2.1), (118.3, 1.65)],
                &[(1.0, 0.0), (0.57, 0.57), (0.0, 0.45), (-0.4, 0.4), (-1.0, 0.0), (0.0, -0.9)],
            ),
        ];
        let ring = |(stations, corners): &(Pairs, Pairs)| -> Vec<Section> {
            let section = |(i, (r, size)): (usize, &(f64, f64))| {
                let plane = turned(i, stations.len(), *r);
                match corners {
                    [] => Section::Region { plane, outline: named([Curve::circle(v2(0.0, 0.0), *size)]) },
                    _ => poly(plane, &corners.iter().map(|(x, y)| (x * size, y * size)).collect::<Vec<_>>()),
                }
            };
            stations.iter().enumerate().map(section).collect()
        };
        for ring in rings.iter().map(ring) {
            let b = Brep::of(&try_solid(&ring, [Leave::Free; 2], true).unwrap());
            b.check_measures().unwrap();
            let ends = Ends {
                start: "start".into(),
                end: "end".into(),
                ranks: [-1, 1],
                ways: Ways::RANKS,
                up: V3::ZERO,
                unknown: [false; 3],
            };
            let (patches, _) = loft(&ring, [Leave::Free; 2], true, &ends).unwrap();
            let volume = patches.iter().map(|patch| below(&patch.surface)).sum::<f64>().abs();
            assert!((b.volume - volume).abs() < 1e-8 * volume, "{} for {volume}", b.volume);
            // No facet is so far from its surface as to be the cause of any of these.
            for wrong in [-1.0, 0.5, 1.5] {
                let b = Brep { volume: b.volume * wrong, ..b.clone() };
                assert!(b.check_measures().is_err());
            }
        }
        // Between two circles that lie far aside, a cone that leans over.
        let (h, r, t) = (0.0075, 0.0052, 0.0033);
        let b =
            Brep::of(&try_solid(&[rnd(0.0, r, 0.0, 0.0), rnd(h, t, -0.024, 0.044)], [Leave::Free; 2], false).unwrap());
        assert!((b.volume / (PI * h * (r * r + r * t + t * t) / 3.0) - 1.0).abs() < 1e-7, "{}", b.volume);
    }

    /// The volume between a surface and the origin.
    fn below(s: &Nurbs) -> f64 {
        const PLACES: [(f64, f64); 5] = [
            (-0.906179845938664, 0.23692688505618908),
            (-0.5384693101056831, 0.47862867049936647),
            (0.0, 0.5688888888888889),
            (0.5384693101056831, 0.47862867049936647),
            (0.906179845938664, 0.23692688505618908),
        ];
        let along = |dir: usize| -> Vec<(f64, f64)> {
            let knots = &s.knots()[dir];
            let spans = knots.windows(2).filter(|w| w[1] > w[0]);
            let parts =
                spans.flat_map(|w| (0..8).map(|i| (w[0] + (w[1] - w[0]) * f64::from(i) / 8.0, (w[1] - w[0]) / 16.0)));
            parts.flat_map(|(from, half)| PLACES.map(|(t, weight)| (from + half * (1.0 + t), half * weight))).collect()
        };
        let (us, vs) = (along(0), along(1));
        let part = |(u, one): &(f64, f64)| {
            vs.iter()
                .map(|(v, two)| {
                    let q = s.at(*u, *v);
                    q.p.dot(q.du.cross(q.dv)) * one * two / 3.0
                })
                .sum::<f64>()
        };
        us.iter().map(part).sum()
    }

    /// Where the top of a dome is beside its tip.
    #[test]
    fn a_dome_reaches_as_far_as_its_surface() {
        let tip = Section::Point { at: v3(2.5, 1.0, 3.0), normal: V3::Z };
        let level = [Leave::Free, Leave::Level { weight: 1.5 }];
        let by = Frame::rotation(V3::ZERO, v3(-0.961, -0.690, -0.544).unit(), 6.1);
        let leaning = try_solid(&[rnd(0.0, 2.0, 0.0, 0.0), tip], level, false).unwrap().moved(&by);
        let surface = leaning.faces.iter().find_map(|f| f.surface.free().cloned()).unwrap();
        let spots = (0..=400).flat_map(|i| (0..=400).map(move |j| [i, j].map(|k| f64::from(k) / 400.0)));
        let top = spots.map(|[u, v]| surface.at(u, v).p.z).fold(f64::MIN, f64::max);
        let box_top = Brep::of(&leaning).bounds.max.z;
        assert!(box_top >= top - 1e-9 && box_top < top + 1e-4, "{box_top}, wanted {top}");
    }

    /// Only upright: any other direction leans the way the loft goes, at its end as well.
    #[test]
    fn a_loft_goes_either_way() {
        let near = |a: &Brep, b: &Brep| {
            let ratios = [a.volume / b.volume, a.area / b.area];
            assert!(ratios.iter().all(|r| (r - 1.0).abs() < 1e-9), "{ratios:?}");
            assert_eq!(kinds(a), kinds(b));
        };
        let made = |sections: &[Section], leave| Brep::of(&try_solid(sections, leave, false).unwrap());
        const F: Leave = Leave::Free;
        let given = [dir(0.0, 1.0), Leave::Level { weight: 1.0 }];
        let bodies = [
            (vec![rnd(0.0, 2.0, 0.0, 0.0), rnd(4.0, 1.0, 0.0, 0.0)], given[0]),
            (vec![sq(0.0, 2.0), rec(3.0, 1.0, 0.8, 0.0, 0.0), sq(6.0, 1.5)], given[0]),
            (vec![tip(4.0, 1.0, 0.5), sq(0.0, 2.0)], given[1]),
            (vec![tip(4.0, 0.0, 0.0), rnd(2.0, 1.5, 0.0, 0.0), rnd(0.0, 2.0, 0.0, 0.0)], given[1]),
        ];
        for (sections, leave) in bodies {
            let back: Vec<Section> = sections.iter().rev().cloned().collect();
            near(&made(&sections, [leave, F]), &made(&back, [F, leave]));
        }
    }

    /// An L of this size.
    fn ell(z: f64, k: f64) -> Section {
        let corners = [(-2.0, -2.0), (2.0, -2.0), (2.0, 0.0), (0.0, 0.0), (0.0, 2.0), (-2.0, 2.0)];
        poly(at(z), &corners.map(|(x, y)| (x * k, y * k)))
    }

    /// Where some have further to go than others, by the volumes Fusion measured.
    #[test]
    fn every_corner_takes_a_direction_by_itself() {
        const F: Leave = Leave::Free;
        let ells = || vec![ell(0.0, 1.0), ell(3.0, 0.5)];
        let aside = |x: f64| vec![sq(0.0, 2.0), rec(4.0, 1.0, 1.0, x, 0.0)];
        let uneven = |z: f64, k: f64| {
            poly(at(z), &[(-2.0, -1.0), (2.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| (x * k, y * k)))
        };
        let stairs = vec![sq(0.0, 1.0), rec(2.0, 1.0, 1.0, 0.5, 0.0), rec(5.0, 1.5, 1.5, 2.0, 0.0)];
        let recs = vec![rec(0.0, 2.0, 1.0, 0.0, 0.0), sq(2.0, 1.0), rec(5.0, 1.0, 2.0, 0.0, 0.0)];
        let lofts = [
            (ells(), [dir(30.0, 1.0), F], 30.65247254619642),
            (ells(), [F, dir(30.0, 2.0)], 7.5645741636228525),
            (ells(), [dir(90.0, 1.0), F], 36.40624999999999),
            (ells(), [dir(0.0, 1.0), F], 25.803568333743662),
            (aside(1.5), [dir(0.0, 1.0), F], 46.116505649085376),
            (aside(1.5), [dir(30.0, 1.0), F], 55.21298184784773),
            (aside(1.5), [dir(60.0, 1.0), F], 62.887890112945044),
            (aside(1.5), [dir(90.0, 1.0), F], 67.97716474366833),
            (aside(0.01), [dir(60.0, 1.0), F], 62.514076327141396),
            (aside(1.5), [dir(60.0, 1.0); 2], 39.965953377132685),
            (aside(1.5), [dir(30.0, 2.0), dir(60.0, 1.0)], 54.97964628825162),
            (ells(), [dir(30.0, 1.0); 2], 22.043227126119444),
            (stairs, [dir(60.0, 1.0), F], 25.00017546041904),
            (recs, [dir(60.0, 1.0), F], 25.942110203661702),
            // Its corners are not all alike, so two of its sides are bowed.
            (vec![uneven(0.0, 1.0), uneven(3.0, 0.5)], [dir(60.0, 1.0), F], 18.119268640956452),
        ];
        for (sections, leave, wanted) in lofts {
            let volume = Brep::of(&try_solid(&sections, leave, false).unwrap()).volume;
            assert!((volume / wanted - 1.0).abs() < 1e-9, "{leave:?}: {volume}, wanted {wanted}");
        }
    }

    /// By how far these rings reach along x in Fusion, and by the volumes of circles beside each other of which one is
    /// drawn from below, where a sketch has its x axis the other way.
    #[test]
    fn the_last_circle_says_where_the_others_begin() {
        let below = |z: f64, r: f64, x: f64, y: f64| {
            let plane = Frame { o: v3(0.0, 0.0, z), x: -V3::X, y: V3::Y, z: -V3::Z };
            Section::Region { plane, outline: named([Curve::circle(v2(-x, y), r)]) }
        };
        let tubes = [
            ([rnd(0.0, 2.0, 0.0, 0.0), rnd(3.0, 1.0, 1.0, 1.0), below(6.0, 1.5, 0.0, 0.0)], 30.75831276927369),
            ([below(0.0, 2.0, 0.0, 0.0), rnd(3.0, 1.0, 1.0, 1.0), rnd(6.0, 1.5, 0.0, 0.0)], 30.751190550130328),
            ([rnd(0.0, 2.0, 0.0, 0.0), below(3.0, 1.0, 1.0, 1.0), rnd(6.0, 1.5, 0.0, 0.0)], 30.75119055013013),
            ([rnd(6.0, 1.5, 0.0, 0.0), rnd(3.0, 1.0, 1.0, 1.0), below(0.0, 2.0, 0.0, 0.0)], 30.758312769273658),
        ];
        for (sections, wanted) in tubes {
            let volume = Brep::of(&try_solid(&sections, [Leave::Free; 2], false).unwrap()).volume;
            assert!((volume / wanted - 1.0).abs() < 1e-9, "{volume}, wanted {wanted}");
        }
        let hoop = |sizes: [f64; 4], first: usize| {
            // On the origin planes XZ and YZ.
            let one = |k: usize| {
                let i = (k + first) % 4;
                let (x, y, z) = if i.is_multiple_of(2) { (V3::X, -V3::Z, V3::Y) } else { (-V3::Z, V3::Y, V3::X) };
                let plane = Frame { o: round_z(90.0 * i as f64).o, x, y, z };
                Section::Region { plane, outline: named([Curve::circle(v2(0.0, 0.0), sizes[i])]) }
            };
            Brep::of(&try_solid(&(0..4).map(one).collect::<Vec<_>>(), [Leave::Free; 2], true).unwrap())
        };
        let uneven = [0.5, 0.7, 0.5, 0.4];
        for (first, reach) in
            [3.5000001851818494, 3.5000038807590212, 3.5000001851818494, 3.5000074789995286].into_iter().enumerate()
        {
            let made = hoop(uneven, first);
            let far = made.bounds.max.x;
            assert!((far - reach).abs() < 1e-12, "{first}: {far}, wanted {reach}");
            // The circle runs as it was drawn, whichever way the loft goes there.
            let circle = made.edges.iter().find(|e| e.kind() == "Circle3D").unwrap().heads();
            assert!(circle.x + circle.y > 0.0, "{first}: {circle:?}");
        }
        let even = hoop([0.5; 4], 0).volume;
        assert!((even / 12.880529879718146 - 1.0).abs() < 1e-8, "{even}");
    }

    #[test]
    fn what_nobody_measured_is_refused() {
        const F: Leave = Leave::Free;
        let refused = |sections: &[Section], leave, what: &str| {
            let error = try_solid(sections, leave, false).map(|_| ()).unwrap_err().to_string();
            assert!(error.contains(what), "{error}");
        };
        let slot = |z: f64| {
            let line = |x: f64, y: f64| Curve::Line { a: v2(-x, y), b: v2(x, y) };
            let arc = |x: f64, start: f64| Curve::Arc { c: v2(x, 0.0), r: 1.0, start, sweep: PI };
            Section::Region {
                plane: at(z),
                outline: named([line(1.0, -1.0), arc(1.0, -PI * 0.5), line(-1.0, 1.0), arc(-1.0, PI * 0.5)]),
            }
        };
        let four = [rnd(0.0, 2.0, 0.0, 0.0), rnd(1.0, 1.0, 0.0, 0.0), rnd(2.0, 2.0, 0.0, 0.0), rnd(3.0, 1.0, 0.0, 0.0)];
        refused(&[sq(0.0, 2.0), ngon(3.0, 3, 1.0)], [F, F], "different numbers of edges");
        refused(&[slot(0.0), slot(3.0)], [F, F], "without a corner");
        refused(&[sq(0.0, 2.0), rnd(3.0, 1.0, 0.5, 0.0)], [F, F], "round the same axis");
        refused(&four, [dir(0.0, 1.0), F], "four sections");
        refused(&four[..3], [dir(0.0, 1.0); 2], "both ends");
        refused(&four[..3], [dir(85.0, 1.0), F], "80 and 90");
        refused(&[rnd(0.0, 2.0, 0.0, 0.0), rnd(3.0, 1.0, 1.0, 0.0)], [dir(0.0, 1.0), F], "one axis");
        refused(&[sq(0.0, 1.0), sq(2.0, 2.0), rnd(4.0, 1.0, 0.0, 0.0)], [F, F], "both lines and arcs");
        refused(&[sq(0.0, 2.0), tip(3.0, 0.0, 0.0)], [dir(0.0, 1.0), F], "a direction at its other end");
        refused(&[sq(0.0, 2.0)], [F, F], "two sections");
        refused(&[ngon(0.0, 3, 2.0), rnd(3.0, 1.0, 0.0, 0.0)], [F, F], "four to eight");
        refused(&[ngon(0.0, 9, 2.0), rnd(3.0, 1.0, 0.0, 0.0)], [F, F], "four to eight");
        refused(&[sq(0.0, 1.0), sq(4.0, 2.0)], [dir(100.0, 1.0), F], "above 90 degrees");
        let uneven = |z: f64| poly(at(z), &[(-2.0, -1.0), (2.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]);
        refused(&[uneven(0.0), uneven(3.0)], [dir(60.0, 1.0); 2], "all alike");
        refused(&[tip(0.0, 0.0, 0.0), tip(3.0, 0.0, 0.0)], [F, F], "not a point");
    }
}
