//! Smaller facets where a free-form face only just touches or misses another face. Facets are a
//! little beside the surface they stand for, and there that little decides what crosses what.

use std::cell::OnceCell;

use crate::brep::{centre, seams, settled_points};
use crate::math::{V3, WELD, v2};
use crate::solid::{Bounds, Facet, FxMap, Solid, edge_key, edges_of};
use crate::surface::{Flat, Surface, settle};
use crate::tree::Tree;

/// How often facets are halved. Each time they come four times as close to their surface.
const ROUNDS: usize = 4;
/// Two faces that lie on one another graze everywhere. More facets than this do not help them.
const MOST: usize = 20_000;
/// How often to look for where two faces are level. They seldom are in more than a few places.
const TRIES: usize = 100;
/// A bound on how far facets are beside their surface, as a part of their size, and on how much they
/// lean from it: quicker to ask than what it really is.
const ROUGH: (f64, f64) = (0.05, 0.4);

/// The two solids with smaller facets where faces of them graze, if there is such a place and one of
/// the faces there is free-form. Sides of facets are split at a `part` of their length.
pub fn closer(a: &Solid, b: &Solid, part: f64) -> Option<[Solid; 2]> {
    let mut out: Option<[Solid; 2]> = None;
    let mut exact = [false; 2];
    let mut round = 0;
    while round < ROUNDS {
        let now = out.as_ref().map_or([a, b], |[a, b]| [a, b]);
        let (marked, level) = grazing(now, round == 0);
        let count = marked.iter().flatten().filter(|m| **m).count();
        if count == 0 || count > MOST {
            break;
        }
        let solids = out.get_or_insert_with(|| [a.clone(), b.clone()]);
        let mut moved = false;
        for (k, solid) in solids.iter_mut().enumerate().filter(|(k, _)| marked[*k].contains(&true)) {
            // What earlier cuts left is on the facets, not on the surface.
            if !exact[k] {
                (exact[k], moved) = (true, true);
                solid.points = settled_points(solid);
                *solid = std::mem::take(solid).unbent();
            }
        }
        if moved {
            continue;
        }
        if !level.is_empty() {
            for (k, solid) in solids.iter_mut().enumerate() {
                level.iter().for_each(|spot| corner(solid, spot.faces[k], spot.places[k]));
            }
            // The facets have other numbers now.
            round += 1;
            continue;
        }
        for (solid, marked) in solids.iter_mut().zip(&marked) {
            halve(solid, marked, part);
        }
        round += 1;
    }
    out
}

/// The two solids with the same points on the curves they share, if they had others. Between two ways to
/// divide such a curve there would be faces without a size. Solids made in one place have the same
/// points, but one that was turned since does not.
pub fn shared(a: &Solid, b: &Solid) -> Option<[Solid; 2]> {
    let mut out: Option<[Solid; 2]> = None;
    // Each time a side gets one point, and few have more than one to get.
    for _ in 0..ROUNDS {
        let now = out.as_ref().map_or([a, b], |[a, b]| [a, b]);
        // Most solids have no two points that may be that near, and to work out the exact ones takes time.
        if (0..2).all(|k| missing(now[k], &now[k].points, &now[1 - k].points, false).is_empty()) {
            break;
        }
        let exact = now.map(settled_points);
        let more = [0, 1].map(|k| missing(now[k], &exact[k], &exact[1 - k], true));
        if more.iter().all(Vec::is_empty) {
            break;
        }
        let solids = out.get_or_insert_with(|| [a.clone(), b.clone()]);
        for ((solid, points), more) in solids.iter_mut().zip(exact).zip(more) {
            solid.points = points;
            let new = solid.points.len() as u32;
            solid.points.extend(more.iter().map(|(_, p)| *p));
            *solid = std::mem::take(solid).unbent();
            divide(solid, &more.iter().zip(new..).map(|((side, _), v)| (*side, v)).collect());
        }
    }
    out
}

/// The sides of facets between two faces of a solid where another solid has a point of the edge, and that
/// point: the one furthest from both ends. The points have to be the exact ones to be `sure`.
fn missing(solid: &Solid, points: &[V3], others: &[V3], sure: bool) -> Vec<((u32, u32), V3)> {
    let mut face_of: FxMap<(u32, u32), u32> = FxMap::default();
    for facet in &solid.facets {
        face_of.extend(edges_of(&facet.loops).map(|side| (side, facet.face)));
    }
    let whole = solid.bounds();
    let near: Vec<V3> = others.iter().copied().filter(|p| whole.touches(&Bounds::of([*p].into_iter()), 0.1)).collect();
    let tree = Tree::new(&near.iter().map(|p| Bounds::of([*p].into_iter())).collect::<Vec<_>>());
    let mut out = Vec::new();
    for (&(a, b), &f) in face_of.iter().filter(|((a, b), _)| a < b) {
        let Some(&g) = face_of.get(&(b, a)).filter(|g| **g != f) else { continue };
        let on = [f, g].map(|f| &solid.faces[f as usize].surface);
        if on.iter().all(|s| s.is_plane()) {
            continue;
        }
        let [p, q] = [a, b].map(|v| points[v as usize]);
        let long = p.dist(q);
        let round = Bounds::of([p, q].into_iter());
        let mut found: Option<(f64, V3)> = None;
        tree.visit(
            |b| round.touches(b, 0.1 * long),
            |i| {
                let at = near[i as usize];
                let (least, off) = (at.dist(p).min(at.dist(q)), (at - p).cross(q - p).len() / long);
                if least > 10.0 * WELD
                    && least < long
                    // On a straight side a point more or less makes no difference.
                    && off > 0.1 * WELD
                    && off < 0.1 * long
                    && (at - p).dot(q - p) > 0.0
                    && (at - q).dot(p - q) > 0.0
                    && found.is_none_or(|(most, _)| least > most)
                    && (!sure || on.iter().all(|s| s.dist(at).abs() < 1e-9))
                    // Beside an edge between two sides that go on in one another a place is on both, too.
                    && on[0].normal(at).cross(on[1].normal(at)).len() > 1e-5
                {
                    found = Some((least, at));
                }
            },
        );
        out.extend(found.map(|(_, at)| (edge_key(a, b), at)));
    }
    out.sort_unstable_by_key(|(side, _)| *side);
    out
}

/// How far a facet is beside its surface, and how much the normal of that leans from its own.
fn beside(solid: &Solid, facet: &Facet) -> (f64, f64) {
    let face = &solid.faces[facet.face as usize];
    if face.surface.is_plane() {
        return (0.0, 0.0);
    }
    let (mut far, mut lean) = (0.0f64, 0.0f64);
    let at = |v: u32| solid.points[v as usize];
    let sum = facet.loops[0].iter().fold(V3::ZERO, |sum, &v| sum + at(v));
    let middles = edges_of(&facet.loops).map(|(p, q)| at(p).lerp(at(q), 0.5));
    for p in middles.chain([sum * (1.0 / facet.loops[0].len() as f64)]) {
        far = far.max(face.surface.dist(p).abs());
    }
    for &v in &facet.loops[0] {
        lean = lean.max(face.surface.normal(at(v)).cross(facet.flat.n).len());
    }
    (far, lean)
}

/// Where a face of each solid are level with one another. What is cut there depends on which of the two
/// is above the other, so both get a corner in that place.
struct Level {
    faces: [u32; 2],
    places: [V3; 2],
}

/// The place near `start` where two surfaces have the same normal: on the one, and across on the other.
fn level(one: &Surface, two: &Surface, start: V3, size: f64) -> Option<[V3; 2]> {
    let mut p = one.project(start);
    for _ in 0..20 {
        let n = one.normal(p);
        let x = n.any_perpendicular();
        let y = n.cross(x);
        let lean = |p: V3| {
            let (n, other) = (one.normal(p), two.normal(two.project(p)));
            let d = other * other.dot(n).signum() - n;
            v2(d.dot(x), d.dot(y))
        };
        let (step, here) = (1e-4 * size, lean(p));
        let [by_x, by_y] = [x, y].map(|way| (lean(one.project(p + way * step)) - here) * (1.0 / step));
        let det = by_x.cross(by_y);
        // Level along a line, and not in one place.
        if det.abs() < 1e-3 * (by_x.dot(by_x) + by_y.dot(by_y)) {
            return None;
        }
        let (a, b) = (by_y.cross(here) / det, here.cross(by_x) / det);
        let far = a.hypot(b);
        p = one.project(p + (x * a + y * b) * (size / far).min(1.0));
        if far < 1e-10 {
            return (p.dist(start) < 2.0 * size).then(|| [p, two.project(p)]);
        }
    }
    None
}

/// The facets of each solid that are so near to one of the other, and so level with it, that their
/// surfaces may touch where they do not or the other way round, and if that is searched for where they
/// are level.
fn grazing(solids: [&Solid; 2], search: bool) -> ([Vec<bool>; 2], Vec<Level>) {
    let mut spots: Vec<Level> = Vec::new();
    let mut out = solids.map(|s| vec![false; s.facets.len()]);
    let boxes = solids.map(|s| {
        let round = |f: &Facet| {
            let b = s.facet_bounds(f);
            let more = if s.faces[f.face as usize].surface.is_plane() { WELD } else { ROUGH.0 * b.size() };
            Bounds { min: b.min - V3 { x: more, y: more, z: more }, max: b.max + V3 { x: more, y: more, z: more } }
        };
        s.facets.iter().map(round).collect::<Vec<_>>()
    });
    let known = solids.map(|s| vec![OnceCell::<(f64, f64)>::new(); s.facets.len()]);
    let mut same: FxMap<(u32, u32), bool> = FxMap::default();
    let mut tries: FxMap<(u32, u32), usize> = FxMap::default();
    let tree = Tree::new(&boxes[1]);
    let mut found = Vec::new();
    for (i, f) in solids[0].facets.iter().enumerate() {
        let touches = |b: &Bounds| boxes[0][i].touches(b, 0.0);
        tree.visit(touches, |j| found.extend(touches(&boxes[1][j as usize]).then_some(j as usize)));
        for j in found.drain(..) {
            let g = &solids[1].facets[j];
            let across = f.flat.n.cross(g.flat.n).len();
            if across > ROUGH.1 {
                continue;
            }
            let (one, two) = (&solids[0].faces[f.face as usize].surface, &solids[1].faces[g.face as usize].surface);
            if one.free().is_none() && two.free().is_none() {
                continue;
            }
            let apart = |flat: &Flat, s: &Solid, facet: &Facet, slack: f64| {
                let heights = facet.loops[0].iter().map(|&v| flat.dist(s.points[v as usize]));
                let (low, high) = heights.fold((f64::MAX, f64::MIN), |(l, h), d| (l.min(d), h.max(d)));
                low > slack || high < -slack
            };
            let rough = ROUGH.0 * (boxes[0][i].size() + boxes[1][j].size());
            if apart(&f.flat, solids[1], g, rough) || apart(&g.flat, solids[0], f, rough) {
                continue;
            }
            let (p, q) =
                (known[0][i].get_or_init(|| beside(solids[0], f)), known[1][j].get_or_init(|| beside(solids[1], g)));
            let slack = p.0 + q.0;
            if slack < WELD
                || across > p.1 + q.1
                || !solids[0].facet_bounds(f).touches(&solids[1].facet_bounds(g), slack)
                || apart(&f.flat, solids[1], g, slack)
                || apart(&g.flat, solids[0], f, slack)
            {
                continue;
            }
            // Faces that go on in one another meet at an edge, and the two have the same points on it.
            let shared = f.loops[0].iter().any(|&v| {
                let p = solids[0].points[v as usize];
                g.loops[0].iter().any(|&w| solids[1].points[w as usize].dist(p) <= WELD)
            });
            if shared || *same.entry((f.face, g.face)).or_insert_with(|| one.same(two).is_some()) {
                continue;
            }
            out[0][i] |= p.0 > 0.0;
            out[1][j] |= q.0 > 0.0;
            let tries = tries.entry((f.face, g.face)).or_insert(0);
            if !search || *tries == TRIES {
                continue;
            }
            *tries += 1;
            // From the smaller of the two, which says more about where it is.
            let (b, c) = (solids[0].facet_bounds(f), solids[1].facet_bounds(g));
            let start = if b.size() < c.size() { b.centre() } else { c.centre() };
            let size = b.size().min(c.size());
            let known =
                |at: &[V3; 2]| spots.iter().any(|s| s.faces == [f.face, g.face] && s.places[0].dist(at[0]) < 1e-6);
            if let Some(places) = level(one, two, start, size).filter(|at| at[0].dist(at[1]) < 2.0 * slack)
                && !known(&places)
            {
                spots.push(Level { faces: [f.face, g.face], places });
            }
        }
    }
    (out, spots)
}

/// Puts a corner of the facets of a face at a place on it, if that is within its border and no facet
/// has to fold for it.
fn corner(solid: &mut Solid, face: u32, place: V3) {
    if solid.faces[face as usize].surface.is_plane() {
        return;
    }
    let slack = 1e-3;
    let round = Bounds::of([place].into_iter());
    let out = solid.faces[face as usize].normal(place);
    // The far side of a thin rod is as near.
    let near: Vec<bool> = (solid.facets.iter())
        .map(|f| f.face == face && f.flat.n.dot(out) > 0.5 && solid.facet_bounds(f).touches(&round, slack))
        .collect();
    let near = in_triangles(solid, &near);
    // How far within each side of a facet the place is, seen from above.
    let within = |f: &Facet| -> [f64; 3] {
        let at = [0, 1, 2].map(|k| solid.points[f.loops[0][k] as usize]);
        [0, 1, 2].map(|k| {
            let (p, q) = (at[k], at[(k + 1) % 3]);
            f.flat.n.cross((q - p).unit()).dot(place - p)
        })
    };
    let least = |w: &[f64; 3]| w[0].min(w[1]).min(w[2]);
    let found = (0..solid.facets.len())
        .filter(|&i| {
            near[i] && solid.facets[i].flat.dist(place).abs() < 0.1 * solid.facet_bounds(&solid.facets[i]).size()
        })
        .map(|i| (i, within(&solid.facets[i])))
        .max_by(|p, q| least(&p.1).total_cmp(&least(&q.1)));
    let Some((i, w)) = found.filter(|(_, w)| least(w) > -slack) else { return };
    let facet = &solid.facets[i];
    let above = facet.flat.dist(place).abs();
    let t = [0, 1, 2].map(|k| facet.loops[0][k]);
    if t.iter().any(|&v| solid.points[v as usize].dist(place) < WELD) {
        return;
    }
    let k = (0..3).fold(0, |k, j| if w[j] < w[k] { j } else { k });
    let (a, b) = (t[k], t[(k + 1) % 3]);
    let beyond = solid.facets.iter().position(|f| edges_of(&f.loops).any(|side| side == (b, a)));
    let other = beyond.map_or(face, |j| solid.facets[j].face);
    let border = other != face || seams(solid).contains_key(&edge_key(a, b));
    let on = [face, other].map(|f| &solid.faces[f as usize].surface);
    // On the side itself, or so near to it that a facet between them would stand on edge.
    let mut at = place;
    let mut on_side = w[k] < 4.0 * above;
    if border {
        at = settle(place, &on);
        on_side = at.dist(place) < 1e-7;
        if !on_side && w[k] < WELD {
            return;
        }
    }
    let new = solid.points.len() as u32;
    solid.points.push(at);
    let sides: Vec<(usize, usize)> = if on_side {
        [Some(i), beyond]
            .into_iter()
            .flatten()
            .filter_map(|i| {
                let of = edges_of(&solid.facets[i].loops).position(|(p, q)| edge_key(p, q) == edge_key(a, b));
                curved(solid, &solid.facets[i]).then_some((i, of?))
            })
            .collect()
    } else {
        vec![(i, 3)]
    };
    let parts = |&(i, side): &(usize, usize)| -> Vec<Facet> {
        let old = &solid.facets[i];
        let t = &old.loops[0];
        (0..t.len()).filter(|k| *k != side).map(|k| piece(solid, old, [t[k], t[(k + 1) % t.len()], new])).collect()
    };
    let stands = |f: &Facet| {
        let at = |k: usize| solid.points[f.loops[0][k] as usize];
        let middle = (at(0) + at(1) + at(2)) * (1.0 / 3.0);
        f.flat.n.dot(solid.faces[f.face as usize].normal(middle)) > 0.5
    };
    if !sides.iter().flat_map(parts).all(|f| stands(&f)) {
        solid.points.pop();
        return;
    }
    if on_side {
        return divide(solid, &FxMap::from_iter([(edge_key(a, b), new)]));
    }
    let new = parts(&(i, 3));
    solid.facets.swap_remove(i);
    solid.facets.extend(new);
}

fn curved(solid: &Solid, facet: &Facet) -> bool {
    !solid.faces[facet.face as usize].surface.is_plane()
}

/// Halves the sides of the marked facets that are not on their surface.
fn halve(solid: &mut Solid, marked: &[bool], part: f64) {
    let wanted: Vec<bool> = solid.facets.iter().zip(marked).map(|(f, m)| *m && curved(solid, f)).collect();
    let marks = in_triangles(solid, &wanted);

    let mut face_of: FxMap<(u32, u32), u32> = FxMap::default();
    for facet in &solid.facets {
        face_of.extend(edges_of(&facet.loops).map(|edge| (edge, facet.face)));
    }
    let seams = seams(solid);
    let mut halves: FxMap<(u32, u32), u32> = FxMap::default();
    for (facet, _) in solid.facets.iter().zip(&marks).filter(|(_, m)| **m) {
        for (a, b) in edges_of(&facet.loops) {
            if halves.contains_key(&edge_key(a, b)) {
                continue;
            }
            let other = face_of.get(&(b, a)).copied().unwrap_or(facet.face);
            let on = [facet.face, other].map(|f| &solid.faces[f as usize].surface);
            // The same surface twice stands for its seam.
            let on: &[&Surface] =
                if other == facet.face && !seams.contains_key(&edge_key(a, b)) { &on[..1] } else { &on };
            // The same way round in both solids, which may share the side.
            let [p, q] = [a, b].map(|v| solid.points[v as usize]);
            let (p, q) = if p.array() < q.array() { (p, q) } else { (q, p) };
            let middle = p.lerp(q, part);
            let place = settle(middle, on);
            if place.dist(middle) > WELD * 0.1 && place.dist(middle) < 0.1 * p.dist(q) {
                halves.insert(edge_key(a, b), solid.points.len() as u32);
                solid.points.push(place);
            }
        }
    }

    divide(solid, &halves);
}

/// Splits sides of facets at points, and the facets with them.
fn divide(solid: &mut Solid, halves: &FxMap<(u32, u32), u32>) {
    let marks: Vec<bool> = solid
        .facets
        .iter()
        .map(|f| curved(solid, f) && edges_of(&f.loops).any(|(a, b)| halves.contains_key(&edge_key(a, b))))
        .collect();
    let marks = in_triangles(solid, &marks);
    let half = |a: u32, b: u32| halves.get(&edge_key(a, b)).copied();
    let mut out = Vec::with_capacity(solid.facets.len());
    for (mut facet, marked) in std::mem::take(&mut solid.facets).into_iter().zip(marks) {
        if !marked {
            if solid.faces[facet.face as usize].surface.is_plane() {
                for points in &mut facet.loops {
                    let n = points.len();
                    let more = |i: usize| [Some(points[i]), half(points[i], points[(i + 1) % n])];
                    *points = (0..n).flat_map(more).flatten().collect();
                }
            }
            out.push(facet);
            continue;
        }
        let t = &facet.loops[0];
        let sides = [half(t[0], t[1]), half(t[1], t[2]), half(t[2], t[0])];
        // Turned so that the sides with a point in the middle come first.
        let count = sides.iter().flatten().count();
        let first = (0..3).find(|i| (0..count).all(|k| sides[(i + k) % 3].is_some())).unwrap_or(0);
        let [a, b, c] = [0, 1, 2].map(|k| t[(first + k) % 3]);
        let near = |p: u32, q: u32, r: u32, s: u32| {
            let at = |v: u32| solid.points[v as usize];
            at(p).dist(at(q)) <= at(r).dist(at(s))
        };
        let pieces = match [0, 1, 2].map(|k| sides[(first + k) % 3]) {
            [Some(p), Some(q), Some(r)] => vec![[a, p, r], [p, b, q], [q, c, r], [p, q, r]],
            [Some(p), Some(q), None] if near(a, q, p, c) => vec![[p, b, q], [a, p, q], [a, q, c]],
            [Some(p), Some(q), None] => vec![[p, b, q], [a, p, c], [p, q, c]],
            [Some(p), ..] => vec![[a, p, c], [p, b, c]],
            _ => vec![[a, b, c]],
        };
        out.extend(pieces.into_iter().map(|t| piece(solid, &facet, t)));
    }
    solid.facets = out;
}

/// A triangle of a facet, with what is its own.
fn piece(solid: &Solid, old: &Facet, t: [u32; 3]) -> Facet {
    let [a, b, c] = t.map(|v| solid.points[v as usize]);
    let n = (b - a).cross(c - a);
    let flat = if n.len() > 1e-14 { Flat::through(a, n) } else { old.flat };
    let mut out = Facet { flat, loops: vec![t.to_vec()], ..old.clone() };
    if let Some(s) = solid.faces[old.face as usize].surface.free() {
        let at = centre(s, &out, &solid.points);
        out.at = v2(s.unwound(0, at.x, old.at.x), s.unwound(1, at.y, old.at.y));
    }
    out
}

/// Cuts the marked facets into triangles, and says which facets are of a marked one now.
fn in_triangles(solid: &mut Solid, marked: &[bool]) -> Vec<bool> {
    let many = |f: &Facet| f.loops.len() > 1 || f.loops[0].len() > 3;
    let cut: Vec<bool> = solid.facets.iter().zip(marked).map(|(f, m)| *m && many(f)).collect();
    if !cut.contains(&true) {
        return marked.to_vec();
    }
    let (mut facets, mut marks) = (Vec::new(), Vec::new());
    for (i, facet) in solid.facets.iter().enumerate().filter(|(i, _)| !cut[*i]) {
        facets.push(facet.clone());
        marks.push(marked[i]);
    }
    let few = Solid {
        points: solid.points.clone(),
        facets: solid.facets.iter().zip(&cut).filter(|(_, c)| **c).map(|(f, _)| f.clone()).collect(),
        faces: Vec::new(),
        open: None,
    };
    for (t, i) in few.triangles() {
        facets.push(piece(solid, &few.facets[i as usize], t));
        marks.push(true);
    }
    solid.facets = facets;
    marks
}
