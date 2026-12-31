//! What a profile sweeps up to a round surface or the skin of a body.
//!
//! That is what the body leaves of a sweep that goes past it, so everything about it is as exact as the body.

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::boolean::{Op, combine};
use crate::build::{Curve, Ends, Profile, Registry, Ways, prism, revolve};
use crate::math::{Frame, V3, v2};
use crate::solid::{Bounds, KernelError, Label, Result, Solid, UNKNOWN};
use crate::surface::Surface;

/// Marks the faces of what a sweep goes up to while it is cut.
const MARK: char = '\u{1}';

/// What a sweep goes up to.
#[derive(Clone, Debug)]
pub enum Stop {
    /// A cylinder, a cone or a sphere, without the ends the face on it has.
    Round {
        surface: Surface,
    },
    Skin {
        solid: Arc<Solid>,
    },
}

/// How a sweep that goes past something ends at it.
#[derive(Clone, Debug)]
pub struct Upto {
    /// The way it goes.
    pub run: V3,
    /// How much its walls lean, either way.
    pub lean: f64,
    /// At the last surface over every point instead of the first.
    pub last: bool,
    /// Whether it may start inside of what it goes up to, and end where it comes out.
    pub inside: bool,
    /// The labels of the end it starts at, and of the one that is to be cut off.
    pub start: Label,
    pub far: Label,
    pub end: Label,
    /// The rank of the new end.
    pub rank: i32,
}

/// A round surface as a solid that reaches out of some bounds. None if they are all behind the tip of a cone.
fn lengthened(registry: &mut Registry, surface: &Surface, bounds: &Bounds) -> Result<Option<Solid>> {
    let ends = Ends {
        start: "start".into(),
        end: "end".into(),
        ranks: [-1, 1],
        ways: Ways::RANKS,
        up: V3::ZERO,
        laid: [None; 3],
    };
    let reach = |o: V3, axis: V3| {
        let (middle, half) = ((bounds.centre() - o).dot(axis), bounds.size() * 0.5 + 1.0);
        (middle - half, middle + half)
    };
    let side: Label = "side".into();
    Ok(Some(match *surface {
        Surface::Cylinder { o, axis, r } => {
            let (low, high) = reach(o, axis);
            let round = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), r), side)]]);
            prism(registry, &Frame::from_normal(o, axis), &round, low, high, 0.0, &ends)?
        }
        Surface::Cone { o, axis, half } => {
            let (_, high) = reach(o, axis);
            if high <= 0.0 {
                return Ok(None);
            }
            let p = [v2(0.0, 0.0), v2(high * half.tan(), high), v2(0.0, high)];
            let line = |i: usize| (Curve::Line { a: p[i], b: p[(i + 1) % 3] }, side.clone());
            revolve(
                registry,
                &Frame::from_normal(o, axis),
                &Profile::new(vec![(0..3).map(line).collect()]),
                0.0,
                TAU,
                &ends,
            )?
        }
        Surface::Sphere { o, r } => {
            let half = Curve::Arc { c: v2(0.0, 0.0), r, start: -TAU / 4.0, sweep: TAU / 2.0 };
            let across = Curve::Line { a: v2(0.0, r), b: v2(0.0, -r) };
            let half = Profile::new(vec![vec![(half, side.clone()), (across, side)]]);
            revolve(registry, &Frame::from_normal(o, V3::Z), &half, 0.0, TAU, &ends)?
        }
        _ => return Err(KernelError::Unsupported("An extrusion up to such a surface".into())),
    }))
}

/// The area of the facets whose face is one of some.
fn area(solid: &Solid, of: impl Fn(&Label) -> bool) -> f64 {
    let facets = solid.facets.iter().filter(|f| of(&solid.faces[f.face as usize].label));
    let ring = |points: &Vec<u32>| {
        let at = |i: usize| solid.points[points[i % points.len()] as usize];
        (1..points.len()).fold(V3::ZERO, |sum, i| sum + (at(i) - at(0)).cross(at(i + 1) - at(0)))
    };
    facets.map(|f| f.loops.iter().map(ring).fold(V3::ZERO, |a, b| a + b).dot(f.flat.n) * 0.5).sum()
}

/// Whether a facet of the skin lies in one of the start.
fn flush(whole: &Solid, start: &Label, stop: &Solid) -> bool {
    let from: Vec<_> = whole.facets.iter().filter(|f| whole.faces[f.face as usize].label == *start).collect();
    stop.facets.iter().any(|f| {
        from.iter().any(|s| {
            s.flat.n.cross(f.flat.n).len() < 1e-9
                && s.flat.dist(stop.points[f.loops[0][0] as usize]).abs() < 1e-7
                && stop.facet_bounds(f).touches(&whole.facet_bounds(s), -1e-7)
        })
    })
}

/// What is left of a sweep that goes past something: up to the first surface over each point of where it starts, or
/// to the last. None if there is nothing over it.
pub fn upto(registry: &mut Registry, whole: &Solid, stop: &Stop, how: &Upto) -> Result<Option<Solid>> {
    let skin = matches!(stop, Stop::Skin { .. });
    let mut stop = match stop {
        Stop::Skin { solid } => (**solid).clone(),
        Stop::Round { surface } => match lengthened(registry, surface, &whole.bounds())? {
            Some(solid) => solid,
            None => return Ok(None),
        },
    };
    let partly = || KernelError::Impossible("What it goes up to does not cover all of its profile.".into());
    let (start, far) = (|l: &Label| *l == how.start, |l: &Label| *l == how.far);
    let marked = |l: &Label| l.starts_with(MARK);
    for face in &mut stop.faces {
        face.label = format!("{MARK}{}", face.label).into();
        face.run = V3::ZERO;
    }
    let all = area(whole, start);
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * all.max(1e-3);
    if flush(whole, &how.start, &stop) {
        return Err(KernelError::Unsupported("An extrusion up to something that is in the plane it starts in".into()));
    }
    let past = combine(whole, &stop, Op::Difference)?;
    let left = area(&past, start);
    // It starts either clear of what it goes up to, or inside of that and goes up to where it comes out.
    let within = near(left, 0.0);
    if if within { !how.inside } else { !near(left, all) } {
        return Err(partly());
    }
    let faces = |solid: &Solid, way: f64| -> Result<()> {
        let least = how.lean.abs().sin() + if how.lean == 0.0 { -1e-9 } else { 1e-6 };
        let turned = |f: &&crate::solid::Facet| marked(&solid.faces[f.face as usize].label);
        match solid.facets.iter().filter(turned).all(|f| f.flat.n.dot(how.run) * way >= least) {
            true => Ok(()),
            false => {
                Err(KernelError::Unsupported("An extrusion up to something with an overhang over its profile".into()))
            }
        }
    };
    let mut out = if how.last {
        if area(whole, far) == 0.0 {
            return Err(KernelError::Unsupported("An extrusion past something with walls that meet before it".into()));
        }
        let beyond: Vec<Solid> = past.lumps().into_iter().filter(|l| area(l, far) > 0.0).collect();
        let [beyond] = &beyond[..] else { return Err(partly()) };
        if area(beyond, start) > 0.0 {
            return if area(&past, marked) == 0.0 { Ok(None) } else { Err(partly()) };
        }
        if !near(area(beyond, far), area(whole, far)) {
            return Err(partly());
        }
        faces(beyond, -1.0)?;
        combine(whole, beyond, Op::Difference)?
    } else {
        let part = if within { combine(whole, &stop, Op::Intersection)? } else { past };
        let lump = part.lumps().into_iter().find(|l| area(l, start) > 0.0).ok_or_else(partly)?;
        if area(&lump, marked) == 0.0 {
            return Ok(None);
        }
        let top = |s: &Solid| s.points.iter().map(|p| p.dot(how.run)).fold(f64::NEG_INFINITY, f64::max);
        if area(&lump, far) > 0.0 || (area(whole, far) == 0.0 && top(&lump) > top(whole) - 1e-7) {
            return Err(partly());
        }
        lump
    };
    if !near(area(&out, start), all) {
        return Err(partly());
    }
    faces(&out, 1.0)?;
    // A step in a skin has the sides of the sweep on one side of it, and what the sweep ends at on the other.
    let steep: Vec<bool> = (0..out.faces.len() as u32)
        .map(|i| out.facets.iter().filter(|f| f.face == i).all(|f| f.flat.n.dot(how.run) < 1e-9))
        .collect();
    for (face, steep) in out.faces.iter_mut().zip(steep) {
        if let Some(label) = face.label.strip_prefix(MARK) {
            face.label = if skin { format!("{}:{label}", how.end).into() } else { how.end.clone() };
            face.rank = how.rank * if steep { 1 } else { 2 };
            // Nobody knows how Fusion lays a sketch on a step in such an end, or on a level one of what leans.
            let level = matches!(face.surface, Surface::Plane { n, .. } if n.cross(how.run).len() < 1e-9);
            let unsure = steep || level && how.lean != 0.0;
            face.up = if face.surface.is_plane() && unsure { UNKNOWN } else { V3::ZERO };
        }
    }
    Ok(Some(out))
}
