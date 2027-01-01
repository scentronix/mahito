//! Moving the faces of a solid: to hollow it out, by taking the smaller one away, and to make a cylinder
//! wider or narrower.

use std::sync::Arc;

use crate::boolean::{Op, combine, crossed, untangle};
use crate::brep::{Brep, Edge, holds_true};
use crate::clearance::{Extent, Shape, nearest};
use crate::math::{V3, WELD};
use crate::solid::{Facet, FxMap, KernelError, Label, Pool, Result, Solid};
use crate::surface::{Flat, Surface, settle};

/// The solid with its faces on other surfaces.
struct Moved {
    solid: Solid,
    /// Whether facets came to cross, and what came of that has to be looked at.
    tangled: bool,
}

/// The solid with its faces moved by `by(face)` along their outward normals, corners kept sharp.
/// Works while no face vanishes; when one would, that is an error.
fn offset(brep: &Brep, by: impl Fn(usize) -> f64, slides: bool) -> Result<Vec<Moved>> {
    let solid = &brep.solid;
    let mut moved: Vec<Surface> = Vec::with_capacity(brep.faces.len());
    let gone = || KernelError::Impossible("That thickness is more than a rounded face has radius for.".to_owned());
    for (f, face) in brep.faces.iter().enumerate() {
        let record = &solid.faces[face.source as usize];
        let d = if record.flip { -by(f) } else { by(f) };
        moved.push(record.surface.offset(d).ok_or_else(gone)?);
    }
    let start = brep.solid.points.clone();
    let mut out = moved_to(brep, &moved, start, slides, hidden, "Hollowing out", too_thin)?;
    out.retain(|inner| inner.solid.facet_volume() > 0.0);
    if out.is_empty() { Err(too_thin()) } else { Ok(out) }
}

/// What the inner side of a face is called.
fn hidden(label: &Label) -> Label {
    format!("{label}:inner").into()
}

fn too_thin() -> KernelError {
    KernelError::Unsupported("Hollowing out a solid that is thinner somewhere than its walls would be".into())
}

/// The solid with its faces on other surfaces, a little away from their own. Its points go straight there
/// from where they `start`, and if it `slides` those along an edge follow the ends of that. In more ways
/// than one where facets cross, the best first.
fn moved_to(
    brep: &Brep,
    moved: &[Surface],
    start: Vec<V3>,
    slides: bool,
    relabel: impl Fn(&Label) -> Label,
    doing: &str,
    folded: impl Fn() -> KernelError,
) -> Result<Vec<Moved>> {
    let solid = &brep.solid;
    let mut face_of = vec![0usize; solid.facets.len()];
    for (f, face) in brep.faces.iter().enumerate() {
        for &i in &face.facets {
            face_of[i as usize] = f;
        }
    }
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); solid.points.len()];
    for (i, facet) in solid.facets.iter().enumerate() {
        for &v in facet.loops.iter().flatten() {
            if !at[v as usize].contains(&face_of[i]) {
                at[v as usize].push(face_of[i]);
            }
        }
    }
    // On a seam a point is on both ends of its surface.
    let chain = chains(brep);
    for edge in brep.edges.iter().filter(|e| e.faces[0] == e.faces[1]) {
        chain(edge).into_iter().flatten().for_each(|v| at[v].push(edge.faces[0] as usize));
    }
    let mut points: Vec<V3> = start
        .into_iter()
        .zip(&at)
        .map(|(p, faces)| settle(p, &faces.iter().map(|&f| &moved[f]).collect::<Vec<_>>()))
        .collect();
    let near = !slides || slide(brep, moved, &mut points);
    let on = |(p, faces): (&V3, &Vec<usize>)| faces.iter().all(|&f| moved[f].dist(*p).abs() < 1e-7);
    if !near || !points.iter().zip(&at).all(on) || slides && !follows(brep, moved, &points) {
        return Err(KernelError::Unsupported(format!("{doing} a solid with a corner this complex")));
    }
    let mut out = Solid { points: Vec::new(), facets: Vec::new(), faces: Vec::new() };
    let mut pool = Pool::default();
    let mut bent = Vec::new();
    for (f, face) in brep.faces.iter().enumerate() {
        let mut record = solid.faces[face.source as usize].clone();
        record.surface = moved[f].clone();
        record.label = relabel(&record.label);
        out.faces.push(record);
    }
    for (i, facet) in solid.facets.iter().enumerate() {
        let ids: Vec<Vec<u32>> =
            facet.loops.iter().map(|l| l.iter().map(|&v| pool.add(points[v as usize])).collect()).collect();
        let normal = |l: &[u32]| {
            let o = pool.points[l[0] as usize];
            (1..l.len() - 1)
                .fold(V3::ZERO, |s, k| s + (pool.points[l[k] as usize] - o).cross(pool.points[l[k + 1] as usize] - o))
        };
        let n = normal(&ids[0]);
        if n.len() < 1e-14 || n.dot(facet.flat.n) <= 0.0 {
            return Err(if moved[face_of[i]].is_plane() {
                folded()
            } else {
                KernelError::Unsupported(format!("{doing} a solid whose rounded face would get narrower"))
            });
        }
        // A hole in the face that has become larger than the face.
        if slides && ids[1..].iter().fold(n, |sum, hole| sum + normal(hole)).dot(n) <= 0.0 {
            return Err(folded());
        }
        let flat = Flat::through(pool.points[ids[0][0] as usize], n);
        if ids.iter().flatten().all(|&v| flat.dist(pool.points[v as usize]).abs() < 1e-8) {
            out.facets.push(Facet { flat, loops: ids, face: face_of[i] as u32, at: facet.at });
        } else if ids.len() == 1 && !slides {
            crate::build::push_facet(&mut out.facets, &pool, ids[0].clone(), face_of[i] as u32);
        } else {
            bent.push(Facet { flat, loops: ids, face: face_of[i] as u32, at: facet.at });
        }
    }
    // Facets that are no longer flat go on as triangles.
    let bent = Solid { points: pool.points, facets: bent, faces: Vec::new() };
    for (corners, i) in bent.triangles() {
        let [a, b, c] = corners.map(|v| bent.points[v as usize]);
        let flat = Flat::through(a, (b - a).cross(c - a));
        out.facets.push(Facet { flat, loops: vec![corners.to_vec()], ..bent.facets[i as usize] });
    }
    out.points = bent.points;
    out.check()?;
    let plain = untangle(&out);
    if let Ok(None) = plain {
        return Ok(vec![Moved { solid: out, tangled: false }]);
    }
    if !slides {
        return Ok(vec![Moved { solid: plain?.unwrap_or(out), tangled: true }]);
    }
    let counts = |b: &Brep| (b.faces.len(), b.edges.len(), b.vertices.len());
    let kept = |solid: &Solid| counts(&Brep::of(solid)) == counts(brep);
    // Facets can cross by a hair where a round face goes on in the next, or in itself, and the faces do not.
    let next = |&[f, g]: &[u32; 2]| f == g || brep.edges.iter().any(|e| e.faces == [f, g] || e.faces == [g, f]);
    let all = plain.ok().flatten().into_iter().chain(crossed(&out).iter().all(next).then_some(out));
    let all: Vec<Moved> = all.filter(kept).map(|solid| Moved { solid, tangled: true }).collect();
    if all.is_empty() { Err(folded()) } else { Ok(all) }
}

/// Whether every face, edge and lump of a solid has a size. Facets that folded over leave some without,
/// and edges that go out and back again.
fn sound(brep: &Brep) -> bool {
    let round = |e: &Edge| {
        let from = e.points[0];
        let twice = e.points.windows(2).fold(V3::ZERO, |sum, w| sum + (w[0] - from).cross(w[1] - from));
        twice.len() > 2e-3 * e.length * e.length
    };
    brep.faces.iter().all(|f| f.area > 1e-9)
        && brep.edges.iter().all(|e| e.length > 1e-7 && (!e.closed() || round(e)))
        && brep.solid.lumps().iter().all(|lump| Brep::of(lump).volume > 0.0)
}

/// The points of the solid that an edge runs through. A free-form edge has some of its own between those.
fn chains(brep: &Brep) -> impl Fn(&Edge) -> Vec<Option<usize>> {
    let bits = |p: V3| p.array().map(f64::to_bits);
    let ids: FxMap<[u64; 3], usize> = brep.solid.points.iter().enumerate().map(|(i, p)| (bits(*p), i)).collect();
    move |edge| edge.points.iter().map(|p| ids.get(&bits(*p)).copied()).collect()
}

/// Whether every edge still goes the way it went, and no two of them met on their way. Where they do, the
/// faces on both sides touch. The facets are too coarse to tell: it takes the surfaces to have been at a
/// larger angle than they turned by.
fn follows(brep: &Brep, moved: &[Surface], points: &[V3]) -> bool {
    let chain = chains(brep);
    let turn = |s: V3, t: V3| s.cross(t).len();
    brep.edges.iter().all(|edge| {
        let faces = edge.faces.map(|f| (brep.surface(f as usize), &moved[f as usize]));
        let own: Vec<(V3, V3)> =
            edge.points.iter().zip(chain(edge)).filter_map(|(p, i)| Some((*p, points[i?]))).collect();
        own.windows(2).all(|w| {
            let [(p, to), (q, next)] = [w[0], w[1]];
            let [f, g] = faces.map(|(was, is)| [was.normal(p), is.normal(to), was.normal(q), is.normal(next)]);
            let angle = (0..4).map(|i| turn(f[i], g[i])).fold(0.0, f64::max);
            let turned = |n: &[V3; 4]| turn(n[0], n[1]).max(turn(n[2], n[3])) + turn(n[0], n[2]).max(turn(n[1], n[3]));
            (q - p).dot(next - to) > 0.0 && (angle < 1e-5 || angle > turned(&f) + turned(&g))
        })
    })
}

/// Takes the points along an edge with its ends, which move along it where a third face cuts it off. An
/// end would pass the points next to it otherwise. False when that takes them so far apart that the
/// facets between them no longer follow a round face.
fn slide(brep: &Brep, moved: &[Surface], points: &mut [V3]) -> bool {
    let chains = chains(brep);
    for edge in brep.edges.iter().filter(|e| !e.closed() && e.points.len() > 2) {
        let on = edge.faces.map(|f| &moved[f as usize]);
        let chain = chains(edge);
        let last = chain.len() - 1;
        let (Some(first), Some(end)) = (chain[0], chain[last]) else { continue };
        let [from, to] = [(0, first), (last, end)].map(|(k, i)| points[i] - settle(edge.points[k], &on));
        if from.len().max(to.len()) < 1e-9 {
            continue;
        }
        let steps: Vec<f64> = edge.points.windows(2).map(|w| w[0].dist(w[1])).collect();
        let (long, mut gone) = (steps.iter().sum::<f64>(), 0.0);
        for k in 1..last {
            gone += steps[k - 1];
            let part = gone / long;
            if let Some(i) = chain[k] {
                points[i] = settle(points[i] + from * (1.0 - part) + to * part, &on);
            }
        }
        let own: Vec<(V3, V3)> =
            edge.points.iter().zip(&chain).filter_map(|(p, i)| Some((*p, points[(*i)?]))).collect();
        for w in own.windows(2) {
            for (s, f) in on.iter().zip(edge.faces) {
                let turn = |s: &Surface, p: V3, q: V3| s.normal(p).cross(s.normal(q)).len();
                let was = turn(brep.surface(f as usize), w[0].0, w[1].0);
                if turn(s, w[0].1, w[1].1) > (was * 1.5).max(0.15) {
                    return false;
                }
            }
        }
    }
    true
}

/// The solid with some of its cylinders at another radius. The faces next to them stay where they are, but
/// for a round that goes over into the cylinder and a cone that is `made` for its end, a chamfer: those keep
/// their size and move along.
pub fn resize(brep: &Brep, cylinders: &[usize], radius: f64, made: impl Fn(&Label) -> bool) -> Result<Solid> {
    is_undivided(brep)?;
    let mut moved: Vec<Surface> = (0..brep.faces.len()).map(|f| brep.surface(f).clone()).collect();
    let mut start = brep.solid.points.clone();
    // The faces next to one, each with a point of the edge between them.
    let beside = |f: usize| {
        let edges = brep.faces[f].loops.iter().flatten().map(|(e, _)| &brep.edges[*e as usize]);
        edges.flat_map(|e| e.faces.map(|g| (g as usize, e.points[0]))).filter(move |(g, _)| *g != f)
    };
    let touch = |f: usize, g: usize, p: V3| brep.normal(f, p).cross(brep.normal(g, p)).len() < 1e-5;
    for &f in cylinders {
        let Surface::Cylinder { o, axis, r } = *brep.surface(f) else {
            return Err(KernelError::Impossible("That face is not a cylinder.".into()));
        };
        let by = radius - r;
        if by.abs() < 1e-9 {
            continue;
        }
        moved[f] = Surface::Cylinder { o, axis, r: radius };
        let across = |g: usize| matches!(*brep.surface(g), Surface::Plane { n, .. } if n.cross(axis).len() < 1e-7);
        let coaxial = |at: V3, way: V3| way.cross(axis).len() < 1e-7 && (at - o).cross(axis).len() < 1e-6;
        for (g, p) in beside(f).filter(|(g, _)| !across(*g) && !cylinders.contains(g)) {
            let (touches, made) = (touch(f, g, p), made(brep.label(g)));
            // A chamfer of something else that reaches the cylinder lies next to it, not past its end.
            let past = |g: usize| (brep.faces[g].centroid - p).dot(axis) * (brep.faces[f].centroid - p).dot(axis) < 0.0;
            moved[g] = match *brep.surface(g) {
                Surface::Cone { o: at, axis: way, half } if made && coaxial(at, way) => {
                    let along = if past(g) { by / half.tan() } else { 0.0 };
                    Surface::Cone { o: at - way * along, axis: way, half }
                }
                Surface::Torus { o: at, axis: way, major, minor } if coaxial(at, way) => {
                    // A round between the cylinder and something slanting would get another size.
                    if touches && beside(g).any(|(h, q)| h != f && !across(h) && touch(g, h, q)) {
                        return Err(KernelError::Unsupported(
                            "Making a cylinder wider or narrower next to this round".into(),
                        ));
                    }
                    Surface::Torus { o: at, axis: way, major: if touches { major + by } else { major }, minor }
                }
                _ if touches || made => {
                    let next = "Making a cylinder wider or narrower next to this fillet, chamfer or bend";
                    return Err(KernelError::Unsupported(next.into()));
                }
                ref stays => stays.clone(),
            };
        }
        // What is round about the axis goes in or out as a whole, so its facets keep their shape. A corner
        // with a face that stays is looked for from where it was.
        let stays = |g: usize| moved[g] == *brep.surface(g);
        let with: Vec<usize> = beside(f).map(|(g, _)| g).filter(|&g| !stays(g)).chain([f]).collect();
        let rest = (0..brep.faces.len()).filter(|&g| stays(g) && !across(g));
        for (g, by) in with.into_iter().map(|g| (g, by)).chain(rest.map(|g| (g, 0.0))) {
            let facets = brep.faces[g].facets.iter().map(|i| &brep.solid.facets[*i as usize]);
            for &v in facets.flat_map(|facet| facet.loops.iter().flatten()) {
                let p = brep.solid.points[v as usize];
                let arm = p - o;
                start[v as usize] = p + (arm - axis * arm.dot(axis)).unit() * by;
            }
        }
    }
    let folded = || KernelError::Unsupported("Making a cylinder so much wider or narrower that a face goes".into());
    let ways = moved_to(brep, &moved, start, true, Label::clone, "Making a cylinder wider or narrower on", folded)?;
    let fits = |way: &Moved| !way.tangled || sound(&Brep::of(&way.solid));
    let solid = ways.into_iter().find(fits).map(|way| way.solid).ok_or_else(folded)?;
    // Of the two, the one with more material has what could come out of it.
    let after = Brep::of(&solid);
    for &f in cylinders {
        let Surface::Cylinder { r, .. } = *brep.surface(f) else { continue };
        let less = (radius < r) != brep.solid.faces[brep.faces[f].source as usize].flip;
        let going = (0..moved.len()).filter(|&g| moved[g] != *brep.surface(g));
        let (whole, side, along): (_, _, Vec<Surface>) = if less {
            (brep, brep.surface(f), going.map(|g| brep.surface(g).clone()).collect())
        } else {
            (&after, &moved[f], going.map(|g| moved[g].clone()).collect())
        };
        if comes_out(whole, side, &along, [r.min(radius), r.max(radius)]) {
            return Err(folded());
        }
    }
    let free: Vec<usize> = (0..after.faces.len()).filter(|&g| after.surface(g).free().is_some()).collect();
    if !free.is_empty() {
        // Facets do not tell where it reaches a free-form face, or where it runs along one.
        let after = Arc::new(after);
        let shape = |f: usize| Shape::new(after.clone(), Extent::Face(f));
        let wide = (0..after.faces.len()).filter(|&f| cylinders.iter().any(|&c| *after.surface(f) == moved[c]));
        for f in wide {
            let own = shape(f);
            let next = |g: usize| {
                after.edges.iter().any(|e| e.faces == [f as u32, g as u32] || e.faces == [g as u32, f as u32])
            };
            if free.iter().any(|&g| !next(g) && nearest(&own, &shape(g), WELD).is_some_and(|n| n.distance < WELD)) {
                return Err(folded());
            }
        }
        if !holds_true(&solid) {
            return Err(folded());
        }
    }
    Ok(solid)
}

/// Whether something of a solid is right below its round face `side`, between two distances from the axis,
/// that a cut to the other one would let come out: a corner, or where an edge or a round face comes nearest.
/// What moves `along` does not.
fn comes_out(brep: &Brep, side: &Surface, along: &[Surface], [low, high]: [f64; 2]) -> bool {
    let Surface::Cylinder { o, axis, .. } = *side else { return false };
    let off = |p: V3| (p - o).cross(axis).len();
    let own: Vec<usize> = (0..brep.faces.len()).filter(|&f| brep.surface(f) == side).collect();
    // Next to its edges also what is below the face beside it, which that edge can reach.
    let next =
        |e: &Edge, p: V3| e.faces.iter().any(|f| own.contains(&(*f as usize))) && e.distance(p) < 10.0 * (high - low);
    let below = |p: V3| own.iter().any(|&f| brep.off_face(f, p).is_some()) || brep.edges.iter().any(|e| next(e, p));
    let stays = |p: V3| along.iter().all(|surface| surface.dist(p).abs() > 1e-7);
    let within = |p: V3, slack: f64| off(p) > low - slack && off(p) < high + slack && stays(p) && below(p);
    let edges = brep.edges.iter().filter(|e| e.faces.iter().all(|f| !own.contains(&(*f as usize))));
    let near = |e: &Edge| {
        let last = e.points.len() - 1;
        let turns = (1..last + usize::from(e.closed())).any(|i| {
            let [a, b, c] = [i - 1, i, if i == last { 1 } else { i + 1 }].map(|k| off(e.points[k]));
            (b - a) * (c - b) <= 0.0 && within(e.points[i], (b - a).abs().max((c - b).abs()))
        });
        let (from, way) = (e.points[0], e.points[last] - e.points[0]);
        let flat = way - axis * way.dot(axis);
        let part = (o - from).dot(flat) / flat.dot(flat);
        let foot = e.kind() == "Line3D" && part > 0.0 && part < 1.0 && within(from + way * part, 0.0);
        turns || foot || !e.closed() && [0, last].iter().any(|&i| within(e.points[i], 0.0))
    };
    let bulges = |g: usize| {
        let Surface::Cylinder { o: at, axis: way, r } = *brep.surface(g) else { return false };
        let across = way.cross(axis);
        if across.len() < 1e-7 {
            return false; // the same all along, so its edges tell
        }
        let n = across.unit();
        // Where the two axes are nearest to one another.
        let along = (o - at).cross(axis).dot(across) / across.dot(across);
        let middle = at + way * along;
        [r, -r].iter().any(|r| within(middle + n * *r, 0.0) && brep.off_face(g, middle + n * *r).is_some())
    };
    edges.into_iter().any(near) || (0..brep.faces.len()).any(bulges)
}

/// Nobody measured where the border between two parts of a face goes when they move apart.
fn is_undivided(brep: &Brep) -> Result<()> {
    if brep.solid.faces.iter().any(|f| !f.cuts.is_empty()) {
        return Err(KernelError::Unsupported("Moving the faces of a body with a divided face".into()));
    }
    Ok(())
}

/// Hollows a solid to walls `thickness` thick, open where the `open` faces were.
pub fn shell(brep: &Brep, open: &[usize], thickness: f64) -> Result<Solid> {
    if thickness <= 0.0 {
        return Err(KernelError::Impossible("A wall needs a thickness above zero.".into()));
    }
    for f in 0..brep.faces.len() {
        let what = match brep.surface(f) {
            Surface::Free(_) => "a free-form face",
            Surface::EllipticalCylinder { .. } => "an elliptical side",
            _ => continue,
        };
        return Err(KernelError::Unsupported(format!("Hollowing out a solid with {what}")));
    }
    is_undivided(brep)?;
    // Where the corners do not need the points along the edges to make room, those stay.
    let mut failed = None;
    for slides in [false, true] {
        let ways = offset(brep, |f| if open.contains(&f) { 0.0 } else { -thickness }, slides);
        for way in ways.unwrap_or_else(|e| {
            failed.get_or_insert(e);
            Vec::new()
        }) {
            let mut out = combine(&brep.solid, &way.solid, Op::Difference)?;
            // The edges inside run as those outside that they are the wall's thickness from.
            for face in &mut out.faces {
                if let Some(outside) = brep.solid.faces.iter().find(|own| face.label == hidden(&own.label)) {
                    let inside = |(flat, left): (Flat, bool)| (Flat { n: -flat.n, d: thickness - flat.d }, !left);
                    face.settled = outside.settled.map(inside);
                }
            }
            if !way.tangled || hollow(brep, open, &out) {
                return Ok(out);
            }
        }
    }
    Err(failed.unwrap_or_else(too_thin))
}

/// Whether a shell is sound, and its inner faces only meet the outer ones where it is open.
fn hollow(brep: &Brep, open: &[usize], out: &Solid) -> bool {
    let out = Brep::of(out);
    let label = |f: u32| out.label(f as usize);
    let inner = |f: u32| !brep.solid.faces.iter().any(|own| own.label == *label(f));
    let opened = |f: u32| open.iter().any(|&o| **label(f) == **brep.label(o) || **label(f) == *hidden(brep.label(o)));
    let apart = |e: &Edge| {
        let [f, g] = e.faces;
        inner(f) == inner(g) || opened(f) || opened(g)
    };
    out.edges.iter().all(apart) && sound(&out)
}
