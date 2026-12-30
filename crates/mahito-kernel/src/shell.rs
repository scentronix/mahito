//! Hollowing a solid out, by moving its faces and taking the smaller solid away.

use crate::boolean::{Op, combine, crossed, untangle};
use crate::brep::{Brep, Edge};
use crate::math::V3;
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
    let mut out = moved_to(brep, &moved, slides, hidden, "Hollowing out", too_thin)?;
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

/// The solid with its faces on other surfaces, a little away from their own. Its points go straight there,
/// and if it `slides` those along an edge follow the ends of that. In more ways than one where facets cross,
/// the best first.
fn moved_to(
    brep: &Brep,
    moved: &[Surface],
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
    let mut points: Vec<V3> = solid
        .points
        .iter()
        .zip(&at)
        .map(|(&p, faces)| settle(p, &faces.iter().map(|&f| moved[f]).collect::<Vec<_>>()))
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
        record.surface = moved[f];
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
            out.facets.push(Facet { flat, loops: ids, face: face_of[i] as u32 });
        } else if ids.len() == 1 && !slides {
            crate::build::push_facet(&mut out.facets, &pool, ids[0].clone(), face_of[i] as u32);
        } else {
            bent.push(Facet { flat, loops: ids, face: face_of[i] as u32 });
        }
    }
    // Facets that are no longer flat go on as triangles.
    let bent = Solid { points: pool.points, facets: bent, faces: Vec::new() };
    for (corners, i) in bent.triangles() {
        let [a, b, c] = corners.map(|v| bent.points[v as usize]);
        let flat = Flat::through(a, (b - a).cross(c - a));
        out.facets.push(Facet { flat, loops: vec![corners.to_vec()], face: bent.facets[i as usize].face });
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
        let on = edge.faces.map(|f| moved[f as usize]);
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

/// Hollows a solid to walls `thickness` thick, open where the `open` faces were.
pub fn shell(brep: &Brep, open: &[usize], thickness: f64) -> Result<Solid> {
    if thickness <= 0.0 {
        return Err(KernelError::Impossible("A wall needs a thickness above zero.".into()));
    }
    // Where the corners do not need the points along the edges to make room, those stay.
    let mut failed = None;
    for slides in [false, true] {
        let ways = offset(brep, |f| if open.contains(&f) { 0.0 } else { -thickness }, slides);
        for way in ways.unwrap_or_else(|e| {
            failed.get_or_insert(e);
            Vec::new()
        }) {
            let out = combine(&brep.solid, &way.solid, Op::Difference)?;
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
