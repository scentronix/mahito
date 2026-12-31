//! What tapers do to a profile: whether its walls stay apart, and what they make where they meet.

use crate::arrange::{inside, segment_distance, signed_area};
use crate::build::{Curve, Ends, Loop, Profile, Registry, push_facet, revolve, side};
use crate::math::{Frame, V2, V3, WELD, v2, v3};
use crate::solid::{Face, Facet, KernelError, Pool, Result, Solid};
use crate::surface::{Flat, Surface};

/// Whether loops, the outside first, still bound a profile: none crosses itself or another, and each
/// hole is in the outside and in no other hole. Two of them may touch in points.
pub(crate) fn apart(loops: &[Vec<V2>]) -> bool {
    let turns = |l: &Vec<V2>| signed_area(l.iter().copied()) > 0.0;
    if loops.iter().enumerate().any(|(i, l)| turns(l) != (i == 0)) {
        return false;
    }
    // From left to right, each with those that are not over yet.
    let mut lines: Vec<(V2, V2, (usize, usize))> = Vec::new();
    for (i, points) in loops.iter().enumerate() {
        for (k, &a) in points.iter().enumerate() {
            let b = points[(k + 1) % points.len()];
            lines.push(if a.x <= b.x { (a, b, (i, k)) } else { (b, a, (i, k)) });
        }
    }
    lines.sort_by(|p, q| p.0.x.total_cmp(&q.0.x));
    // A hole has to be outside another, and inside the outside.
    let beside =
        |p: V2, of: usize, other: usize| inside(p, std::iter::once(loops[other].as_slice())) == (other == 0 && of != 0);
    let mut open: Vec<usize> = Vec::new();
    for (n, &(a, b, (i, k))) in lines.iter().enumerate() {
        open.retain(|&m| lines[m].1.x >= a.x - WELD);
        let (low, high) = (a.y.min(b.y) - WELD, a.y.max(b.y) + WELD);
        for &m in &open {
            let (c, d, (j, l)) = lines[m];
            let count = loops[i].len();
            if (i == j && ((k + 1) % count == l || (l + 1) % count == k)) || c.y.min(d.y) > high || c.y.max(d.y) < low {
                continue;
            }
            match meeting((a, b), (c, d)) {
                Meeting::None => {}
                Meeting::Point if i != j && beside((a + b) * 0.5, i, j) && beside((c + d) * 0.5, j, i) => {}
                _ => return false,
            }
        }
        open.push(n);
    }
    let boxes: Vec<(V2, V2)> = loops
        .iter()
        .map(|l| {
            let least = l.iter().fold(l[0], |m, p| v2(m.x.min(p.x), m.y.min(p.y)));
            (least, l.iter().fold(l[0], |m, p| v2(m.x.max(p.x), m.y.max(p.y))))
        })
        .collect();
    (1..loops.len()).all(|i| {
        (0..loops.len()).filter(|&j| j != i).all(|j| {
            let ((a, b), (c, d)) = (boxes[i], boxes[j]);
            if a.x > d.x || c.x > b.x || a.y > d.y || c.y > b.y {
                return j != 0;
            }
            let ends = || loops[j].iter().zip(loops[j].iter().cycle().skip(1));
            let clear = |p: &&V2| ends().all(|(a, b)| segment_distance(**p, *a, *b) > WELD);
            loops[i].iter().find(clear).is_some_and(|p| beside(*p, i, j))
        })
    })
}

enum Meeting {
    None,
    Point,
    /// They cross, or lie on one another.
    More,
}

fn meeting((a, b): (V2, V2), (c, d): (V2, V2)) -> Meeting {
    let off = |p: V2, q: V2, r: V2| (q - p).unit().cross(r - p);
    let sides = [(a, b, c, d), (c, d, a, b)].map(|(p, q, r, s)| (off(p, q, r), off(p, q, s)));
    if sides.iter().any(|(r, s)| (*r > WELD && *s > WELD) || (*r < -WELD && *s < -WELD)) {
        return Meeting::None;
    }
    if sides.iter().all(|(r, s)| r.abs() > WELD && s.abs() > WELD) {
        return Meeting::More;
    }
    let near = |p: V2, (a, b): (V2, V2)| segment_distance(p, a, b) <= WELD;
    let touching: Vec<V2> = [(a, (c, d)), (b, (c, d)), (c, (a, b)), (d, (a, b))]
        .iter()
        .filter(|(p, l)| near(*p, *l))
        .map(|t| t.0)
        .collect();
    match &touching[..] {
        [] => Meeting::None,
        [first, rest @ ..] if rest.iter().all(|p| p.dist(*first) <= WELD * 4.0) => Meeting::Point,
        _ => Meeting::More,
    }
}

/// What is behind every one of these planes, of which that has to be a bounded part of space around `middle`.
pub(crate) fn behind(bounds: Vec<(Flat, Face)>, middle: V3, reach: f64) -> Result<Solid> {
    let mut pool = Pool::default();
    let mut facets: Vec<Facet> = Vec::new();
    for (i, (flat, _)) in bounds.iter().enumerate() {
        let (x, y) = flat.axes();
        let o = middle - flat.n * flat.dist(middle);
        let far = reach * 4.0;
        let mut points: Vec<V3> =
            [(-far, -far), (far, -far), (far, far), (-far, far)].iter().map(|(a, b)| o + x * *a + y * *b).collect();
        if (points[1] - points[0]).cross(points[2] - points[0]).dot(flat.n) < 0.0 {
            points.reverse();
        }
        for (other, _) in bounds.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, b)| b) {
            let mut kept = Vec::with_capacity(points.len() + 1);
            for k in 0..points.len() {
                let (a, b) = (points[k], points[(k + 1) % points.len()]);
                let (p, q) = (other.dist(a), other.dist(b));
                if p <= 0.0 {
                    kept.push(a);
                }
                if (p < 0.0 && q > 0.0) || (p > 0.0 && q < 0.0) {
                    kept.push(a.lerp(b, p / (p - q)));
                }
            }
            points = kept;
        }
        let ids = points.into_iter().map(|p| pool.add(p)).collect();
        push_facet(&mut facets, &pool, ids, i as u32);
    }
    let faces = bounds.into_iter().map(|(_, face)| face).collect();
    let solid = Solid { points: pool.points, facets, faces };
    solid.check()?;
    Ok(solid.compact())
}

/// A prism whose walls lean inwards until nothing is left between them. Fusion lets it end there, in a
/// point or a ridge.
pub(crate) fn closing(
    registry: &mut Registry,
    plane: &Frame,
    loops: &[Loop<Curve>],
    (from, to): (f64, f64),
    slope: f64,
    ends: &Ends,
) -> Result<Solid> {
    let other = "A taper that brings walls together, other than those round a circle or a convex outline of lines,";
    let refuse = || Err(KernelError::Unsupported(other.into()));
    let ([curves], true) = (loops, slope < 0.0) else { return refuse() };
    if let [(Curve::Arc { c, r, .. }, label)] = &curves[..] {
        let axis = Frame { o: plane.at(*c) + plane.z * from, ..*plane };
        let outline = [v2(0.0, 0.0), v2(*r, 0.0), v2(0.0, -r / slope)];
        let labels = [&ends.start, label, &ends.end];
        let line = |i: usize| (Curve::Line { a: outline[i], b: outline[(i + 1) % 3] }, labels[i].clone());
        let cone = Profile::of(vec![(0..3).map(line).collect()]);
        let mut solid = revolve(registry, &axis, &cone, 0.0, std::f64::consts::TAU, ends)?;
        for face in &mut solid.faces {
            let flat = face.surface.is_plane();
            (face.rank, face.run) = if flat { (ends.ranks[0], V3::ZERO) } else { (0, plane.z) };
            face.up = if flat && from.abs() < WELD { ends.up } else { V3::ZERO };
        }
        ends.note(&mut solid.faces);
        return Ok(solid);
    }
    let n = curves.len();
    let mut points = Vec::new();
    let mut bounds = Vec::new();
    for (i, (curve, label)) in curves.iter().enumerate() {
        let (&Curve::Line { a, b }, &Curve::Line { a: c, b: d }) = (curve, &curves[(i + 1) % n].0) else {
            return refuse();
        };
        if (b - a).unit().cross((d - c).unit()) < -1e-9 {
            return refuse();
        }
        let flat = Curve::Line { a, b };
        let along = (b - a).unit();
        let normal = plane.dir(v3(along.y, -along.x, -slope)).unit();
        let o = plane.at(a) + plane.z * from;
        points.push(o);
        let wall = Face { surface: Surface::Plane { o, n: normal }, run: plane.z, ..side(plane, &flat, label) };
        bounds.push((Flat::through(o, normal), wall));
    }
    for (height, label, rank, out) in [(from, &ends.start, ends.ranks[0], -1.0), (to, &ends.end, ends.ranks[1], 1.0)] {
        let (o, normal) = (plane.o + plane.z * height, plane.z * out);
        let up = if height.abs() < WELD { ends.up } else { V3::ZERO };
        let cap = Face { rank, up, ..Face::new(Surface::Plane { o, n: normal }, false, label.clone()) };
        bounds.push((Flat::through(o, normal), cap));
    }
    let middle = points.iter().fold(V3::ZERO, |sum, p| sum + *p) * (1.0 / points.len() as f64);
    let reach = points.iter().map(|p| p.dist(middle)).fold(to - from, f64::max);
    let mut solid = behind(bounds, middle, reach)?;
    ends.note(&mut solid.faces);
    Ok(solid)
}
