//! What a profile sweeps between two planes, either of which may slant.

use crate::build::{Curve, Ends, Loop, Profile, Registry, check_profile, outline, push_facet, ranked, side};
use crate::math::{Frame, V2, V3, v2, v3};
use crate::solid::{Face, Facet, KernelError, Pool, Result, Solid};
use crate::surface::{Flat, Surface};

/// How far two planes may pass one another and still touch.
const SLACK: f64 = 1e-7;

/// How finely an arc is looked through for where something is least, before that is narrowed down.
const LOOKS: usize = 64;

/// The way out of what a profile bounds, at a point of one of its curves.
fn outward(curve: &Curve, t: f64) -> V2 {
    match *curve {
        Curve::Line { a, b } => -(b - a).unit().left(),
        Curve::Arc { c, sweep, .. } => (curve.at(t) - c).unit() * sweep.signum(),
    }
}

/// How fast a point of a profile moves when all its curves move outwards, its corners kept sharp.
fn spread(curves: &Loop<Curve>, i: usize, t: f64) -> V2 {
    let own = outward(&curves[i].0, t);
    if t > 0.0 {
        return own;
    }
    let before = outward(&curves[(i + curves.len() - 1) % curves.len()].0, 1.0);
    (before + own) * (1.0 / (1.0 + before.dot(own)))
}

/// The least that something is along a curve. It has to be smooth there.
fn least(curve: &Curve, f: &dyn Fn(f64) -> f64) -> f64 {
    if matches!(curve, Curve::Line { .. }) {
        return f(0.0);
    }
    let at = |i: usize| i as f64 / LOOKS as f64;
    let low = (0..=LOOKS).min_by(|a, b| f(at(*a)).total_cmp(&f(at(*b)))).unwrap_or(0);
    let (mut a, mut b) = (at(low.saturating_sub(1)), at((low + 1).min(LOOKS)));
    for _ in 0..60 {
        let (p, q) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if f(p) < f(q) { b = q } else { a = p }
    }
    f((a + b) * 0.5).min(f(at(low)))
}

/// The solid whose sides go from a profile in `plane` along `run`, leaning outwards by an angle, or inwards if
/// that is below zero, from the plane `base` to the plane `top`. The profile need not be between those.
pub fn between(
    registry: &mut Registry,
    (plane, run): (&Frame, V3),
    profile: &Profile,
    taper: f64,
    [base, top]: [&Flat; 2],
    ends: &Ends,
) -> Result<Solid> {
    check_profile(profile)?;
    let loops = profile.plain_for("Extruding up to or from a slant")?;
    let drawn = || loops.iter().flatten();
    let lean = if taper.abs() < 1e-12 { 0.0 } else { taper.tan() };
    let straight = run.dist(plane.z) < 1e-12;
    if !straight && drawn().any(|(curve, _)| !matches!(curve, Curve::Line { .. })) {
        return Err(KernelError::Unsupported("A round wall that leans from a start that slants".into()));
    }
    let ruling = |curves: &Loop<Curve>, i: usize, t: f64| -> (V3, V3) {
        let out = if lean == 0.0 { V2::default() } else { spread(curves, i, t) * lean };
        (plane.at(curves[i].0.at(t)), run + plane.dir(v3(out.x, out.y, 0.0)))
    };
    // How far along its way from the profile a wall meets a plane, where it does.
    let reach = |flat: &Flat, (p, way): (V3, V3)| {
        let along = flat.n.dot(way);
        if along * flat.n.dot(run) > 1e-9 { -flat.dist(p) / along } else { f64::INFINITY }
    };
    let (mut span, mut low, mut high) = ([f64::INFINITY, f64::NEG_INFINITY], f64::INFINITY, f64::NEG_INFINITY);
    for curves in &loops {
        for (i, (curve, _)) in curves.iter().enumerate() {
            let at = |t: f64| [base, top].map(|flat| reach(flat, ruling(curves, i, t)));
            if (0..LOOKS).any(|k| at(k as f64 / LOOKS as f64).iter().any(|s| s.is_infinite())) {
                return Err(KernelError::Unsupported("An end that leans as much as the walls it is to cut off".into()));
            }
            let height = |t: f64| at(t)[1] - at(t)[0];
            span = [span[0].min(least(curve, &height)), span[1].max(-least(curve, &|t| -height(t)))];
            low = low.min(least(curve, &|t| at(t)[0]));
            high = high.max(-least(curve, &|t| -at(t)[1]));
        }
    }
    if span[0] < -SLACK {
        return Err(KernelError::Unsupported("An extrusion whose two ends cross".into()));
    }
    if span[1] < SLACK {
        return Err(KernelError::Impossible("The extrusion has no height.".into()));
    }
    // The walls may not have met by either end.
    if lean != 0.0 {
        profile.grown(low * lean)?;
        profile.grown(high * lean)?;
    }

    let wall = |curve: &Curve, label: &_| match *curve {
        _ if straight && lean == 0.0 => side(plane, curve, label),
        Curve::Line { a, b } => {
            let d = (b - a).unit();
            let way = run + plane.dir(v3(d.y, -d.x, 0.0)) * lean;
            let n = plane.dir(v3(d.x, d.y, 0.0)).cross(way).unit();
            Face::new(Surface::Plane { o: plane.at(a), n }, false, Clone::clone(label))
        }
        Curve::Arc { c, r, sweep, .. } => {
            // The radius grows with height by the taper, or shrinks for a hole's wall.
            let slope = lean * sweep.signum();
            let axis = if slope > 0.0 { plane.z } else { -plane.z };
            let o = plane.at(c) - plane.z * (r / slope);
            Face::new(Surface::Cone { o, axis, half: slope.abs().atan() }, sweep < 0.0, Clone::clone(label))
        }
    };
    let mut faces: Vec<Face> = drawn().map(|(curve, label)| wall(curve, label)).collect();
    let caps = faces.len() as u32;
    let outwards = |flat: &Flat, out: f64| if flat.n.dot(run) * out > 0.0 { *flat } else { flat.flipped() };
    let [below, above] = [outwards(base, -1.0), outwards(top, 1.0)];
    let own = Flat::through(plane.o, plane.z);
    for (flat, label) in [(below, &ends.start), (above, &ends.end)] {
        let up = if flat.same(&own) { ends.up } else { V3::ZERO };
        let surface = Surface::Plane { o: flat.n * flat.d, n: flat.n };
        faces.push(Face { up, ..Face::new(surface, false, label.clone()) });
    }

    let points = outline(&profile.loops, |curve| registry.stops_of(plane, curve));
    let mut first = 0;
    let mut pool = Pool::default();
    let mut facets = Vec::new();
    let (mut lower, mut upper) = (Vec::new(), Vec::new());
    for (curves, points) in loops.iter().zip(&points) {
        let mut rows = [Vec::new(), Vec::new()];
        let mut last = None;
        for (p, curve) in points {
            // At the first point of a curve its neighbour counts as well.
            let i = curve - first;
            let (from, mut way) = (plane.at(*p), run);
            if lean != 0.0 {
                let out = match curves[i].0 {
                    Curve::Arc { c, sweep, .. } if last == Some(i) => (*p - c).unit() * sweep.signum(),
                    _ => spread(curves, i, 0.0),
                } * lean;
                way += plane.dir(v3(out.x, out.y, 0.0));
            }
            last = Some(i);
            for (row, flat) in rows.iter_mut().zip([base, top]) {
                row.push(pool.add(from + way * reach(flat, (from, way))));
            }
        }
        let [low, high] = rows;
        for i in 0..points.len() {
            let j = (i + 1) % points.len();
            push_facet(&mut facets, &pool, vec![low[i], low[j], high[j], high[i]], points[i].1 as u32);
        }
        lower.push(low.into_iter().rev().collect());
        upper.push(high);
        first += curves.len();
    }
    facets.push(Facet::new(below, lower, caps));
    facets.push(Facet::new(above, upper, caps + 1));
    let solid = Solid { points: pool.points, facets, faces: ranked(faces, caps as usize, ends, run) };
    solid.check()?;
    Ok(solid)
}

/// The least and the most that `slope · p + c` is over a profile of these loops.
pub fn extremes(loops: &[Loop<Curve>], slope: V2, c: f64) -> [f64; 2] {
    let level = |p: V2| slope.dot(p) + c;
    let mut out = [f64::INFINITY, f64::NEG_INFINITY];
    let mut see = |value: f64| out = [out[0].min(value), out[1].max(value)];
    for (curve, _) in loops.iter().flatten() {
        see(level(curve.at(0.0)));
        see(level(curve.at(1.0)));
        if let Curve::Arc { c, r, start, sweep } = *curve {
            for way in [slope.angle(), slope.angle() + std::f64::consts::PI] {
                // How far round the arc has to go to get there.
                let turn = ((way - start) * sweep.signum()).rem_euclid(std::f64::consts::TAU);
                if turn < sweep.abs() {
                    see(level(c + v2(way.cos(), way.sin()) * r));
                }
            }
        }
    }
    out
}
