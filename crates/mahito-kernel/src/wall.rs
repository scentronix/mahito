//! Walls along an outline: where its curves come to lie when all of them move sideways.

use std::f64::consts::{PI, TAU};

use crate::arrange::signed_area;
use crate::build::{Curve, Loop, Profile, rough, tangents};
use crate::math::V2;
use crate::solid::{KernelError, Label, Result};
use crate::taper::apart;

/// Corners where the two curves are this close need no mending.
const SAME: f64 = 1e-8;

/// The curves moved to their right, which for a boundary is out of what it bounds. Corners stay sharp: a line
/// goes straight on for that and an arc round its circle. What came past its neighbours is still there, as a
/// piece that runs the wrong way.
pub fn beside(curves: &Loop<Curve>, by: f64, closed: bool) -> Result<Loop<Curve>> {
    let mut moved = Loop::<Curve>::new();
    for (curve, label) in curves {
        let curve = match *curve {
            Curve::Line { a, b } => {
                let out = -(b - a).unit().left() * by;
                Curve::Line { a: a + out, b: b + out }
            }
            Curve::Arc { c, r, start, sweep } => {
                let r = r + by * sweep.signum();
                if r.abs() < SAME {
                    // Nothing is left of it, and its neighbours meet in its centre.
                    if curves.len() == 1 {
                        return Ok(Loop::<Curve>::new());
                    }
                    continue;
                }
                Curve::Arc { c, r: r.abs(), start: if r > 0.0 { start } else { start + PI }, sweep }
            }
        };
        moved.push((curve, label.clone()));
    }
    let n = moved.len();
    if n < 2 {
        return Ok(moved);
    }
    let corners = (0..if closed { n } else { n - 1 })
        .map(|i| corner(&moved[i].0, &moved[(i + 1) % n].0))
        .collect::<Result<Vec<V2>>>()?;
    for (i, (curve, _)) in moved.iter_mut().enumerate() {
        let end = corners.get(i).copied();
        let start = if i > 0 { Some(corners[i - 1]) } else { closed.then(|| corners[n - 1]) };
        *curve = trimmed(curve, start, end)?;
    }
    Ok(moved)
}

fn corner(before: &Curve, after: &Curve) -> Result<V2> {
    let (p, q) = (before.at(1.0), after.at(0.0));
    if p.dist(q) < SAME {
        return Ok(p);
    }
    // They cross each other there the same way as they did at the corner itself.
    let turn = tangents(before).1.cross(tangents(after).0);
    let way = |curve: &Curve, at: V2| match curve {
        Curve::Line { a, b } => (*b - *a).unit(),
        Curve::Arc { c, sweep, .. } => (at - *c).unit().left() * sweep.signum(),
    };
    let fits = |at: &V2| way(before, *at).cross(way(after, *at)) * turn > 0.0;
    let near = |at: &V2| at.dist(p) + at.dist(q);
    let found = meet(before, after).into_iter().filter(fits).min_by(|a, b| near(a).total_cmp(&near(b)));
    found.ok_or_else(|| KernelError::Unsupported("A wall whose sides do not meet again at a corner".into()))
}

/// Where the whole lines and circles that two curves are parts of meet.
fn meet(p: &Curve, q: &Curve) -> Vec<V2> {
    match (*p, *q) {
        (Curve::Line { a, b }, Curve::Line { a: c, b: d }) => {
            let (u, v) = ((b - a).unit(), (d - c).unit());
            let det = u.cross(v);
            if det.abs() < 1e-9 { Vec::new() } else { vec![a + u * ((c - a).cross(v) / det)] }
        }
        (Curve::Line { a, b }, Curve::Arc { c, r, .. }) | (Curve::Arc { c, r, .. }, Curve::Line { a, b }) => {
            let u = (b - a).unit();
            let foot = a + u * (c - a).dot(u);
            let half = r * r - (foot - c).dot(foot - c);
            if half <= 0.0 { Vec::new() } else { vec![foot + u * half.sqrt(), foot - u * half.sqrt()] }
        }
        (Curve::Arc { c, r, .. }, Curve::Arc { c: d, r: s, .. }) => {
            let gap = c.dist(d);
            if gap < 1e-9 {
                return Vec::new();
            }
            let u = (d - c) * (1.0 / gap);
            let along = (gap * gap + r * r - s * s) / (2.0 * gap);
            let half = r * r - along * along;
            let foot = c + u * along;
            if half <= 0.0 { Vec::new() } else { vec![foot + u.left() * half.sqrt(), foot - u.left() * half.sqrt()] }
        }
    }
}

/// The same curve from one point on it to another.
fn trimmed(curve: &Curve, from: Option<V2>, to: Option<V2>) -> Result<Curve> {
    Ok(match *curve {
        Curve::Line { a, b } => Curve::Line { a: from.unwrap_or(a), b: to.unwrap_or(b) },
        Curve::Arc { c, r, start, sweep } => {
            let near = |p: Option<V2>, angle: f64| {
                p.map_or(angle, |p| angle + ((p - c).angle() - angle + PI).rem_euclid(TAU) - PI)
            };
            let (from, to) = (near(from, start), near(to, start + sweep));
            if (to - from).abs() > TAU - 1e-6 {
                return Err(KernelError::Unsupported("A wall along an arc that grows into a whole circle".into()));
            }
            Curve::Arc { c, r, start: from, sweep: to - from }
        }
    })
}

/// How many times curves that close go round a point.
pub fn turns(loops: &[Loop<Curve>], p: V2) -> i32 {
    let step = |a: V2, b: V2| (a - p).cross(b - p).atan2((a - p).dot(b - p));
    let round = |curve: &Curve| match curve {
        Curve::Line { a, b } => step(*a, *b),
        Curve::Arc { .. } => {
            (0..256).map(|i| step(curve.at(f64::from(i) / 256.0), curve.at(f64::from(i + 1) / 256.0))).sum()
        }
    };
    (loops.iter().flatten().map(|(curve, _)| round(curve)).sum::<f64>() / TAU).round() as i32
}

/// The area between two sides of curves that do not close, so far to the left of them and so far to the right.
/// Its ends are square to the curves.
pub fn band(
    curves: &Loop<Curve>,
    left: f64,
    right: f64,
    [begin, finish]: [Label; 2],
    other: &Label,
) -> Result<Profile> {
    let (one, two) = (beside(curves, -left, false)?, beside(curves, right, false)?);
    let start = |l: &Loop<Curve>| l[0].0.at(0.0);
    let end = |l: &Loop<Curve>| l[l.len() - 1].0.at(1.0);
    let whole = |l: &Loop<Curve>| {
        l.len() == curves.len()
            && l.iter().zip(curves).all(|((a, _), (b, _))| match (a, b) {
                (Curve::Line { a: p, b: q }, Curve::Line { a, b }) => (*q - *p).dot(*b - *a) > 0.0,
                (Curve::Arc { sweep: p, start: a, .. }, Curve::Arc { sweep: q, start: b, .. }) => {
                    p * q > 0.0 && (a - b).abs() < PI
                }
                _ => false,
            })
    };
    let refuse = || KernelError::Unsupported("A wall along open curves that runs into itself".into());
    if !whole(&one) || !whole(&two) {
        return Err(refuse());
    }
    let caps =
        [(Curve::Line { a: end(&two), b: end(&one) }, finish), (Curve::Line { a: start(&one), b: start(&two) }, begin)];
    let [finish, begin] = caps;
    let mut round = two;
    round.push(finish);
    round.extend(one.iter().rev().map(|(c, l)| (c.reversed(), format!("{l}{other}").as_str().into())));
    round.push(begin);
    let loops = vec![round];
    let corners = rough(&loops);
    if signed_area(corners[0].iter().copied()) <= 0.0 || !apart(&corners) {
        return Err(refuse());
    }
    Ok(Profile::of(loops))
}
