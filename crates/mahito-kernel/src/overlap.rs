//! What two solids have in common, and how much that is.
//!
//! The facets are cut, and what that gives is measured on the exact surfaces. It is right but for where
//! the two boundaries are as close to each other as facets are to their faces: there the facets can
//! cross where the faces do not, or miss each other where those do. How much that can come to is known,
//! and while it matters the facets there are made smaller.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::boolean::{Op, combine_facets};
use crate::brep::Brep;
use crate::clearance::{Extent, On, Piece, SLIP, Shape, apart, between, chord_key, curve, meeting, search};
use crate::math::{Frame, V3, WELD};
use crate::solid::{Facet, FxMap, KernelError, Result, Solid, edge_key};
use crate::surface::{Flat, Surface};

/// What two solids have in common.
#[derive(Clone, Debug)]
pub enum Overlap {
    /// They are apart, or only touch.
    Nothing,
    Part(Box<Brep>),
    /// They do overlap, but by so little that the facets cannot tell how much.
    Thin,
}

/// How much two cuts may differ, and how much of a volume may be in doubt. At the worst half of that
/// is really missing.
const STEADY: f64 = 1e-3;
const SHARE: f64 = 0.02;

/// How often facets are made smaller, each time to a quarter of the chord height, and how many of
/// their sides at most. More often than in a boolean that makes a solid: here two cuts have to give the
/// same volume, and what is too thin to be told is an answer too.
const ROUNDS: usize = 9;
const MANY: usize = 8_000;

/// How often triangles that would fold over get other sides. Each time the ones beside them can do so in turn.
const FLIPS: usize = 8;

const ONE: &str = "one";
const TWO: &str = "two";

/// What two solids have in common, or an error if it cannot be told whether they overlap. `solids` are
/// the two as they were made, which the shapes were taken from.
pub fn overlap(a: &Shape, b: &Shape, solids: [&Solid; 2]) -> Result<Overlap> {
    let Some((_, inside)) = meeting(a, b).filter(|(near, _)| near.distance < WELD) else {
        return Ok(Overlap::Nothing);
    };
    let sure = inside || crosses(a, b);
    // Far from the origin rounding takes digits away, so it is worked out where that is near.
    let (one, two) = (&a.brep.bounds, &b.brep.bounds);
    let middle = (one.min.max(two.min) + one.max.min(two.max)) * 0.5;
    // The faces of each are told apart by their labels.
    let mut now = [(solids[0], ONE), (solids[1], TWO)].map(|(solid, name)| {
        let mut solid = solid.moved(&Frame::translation(-middle));
        solid.faces.iter_mut().for_each(|f| f.label = name.into());
        solid
    });
    let mut steady = false;
    let mut before: Option<f64> = None;
    let mut trouble = None;
    for _ in 0..ROUNDS {
        let shapes = now.each_ref().map(|solid| Shape::new(Arc::new(Brep::traced(solid).0), Extent::Whole));
        let close = close(&shapes[0], &shapes[1]);
        let flat = close.chords.iter().all(|c| c.is_empty());
        match cut(&now[0], &now[1]) {
            Ok((lumps, lost)) => {
                let volume: f64 = lumps.iter().map(|lump| lump.volume).sum();
                steady = volume > 0.0 && (flat || before.is_some_and(|b| (volume - b).abs() <= STEADY * volume));
                if steady && close.doubt + lost <= SHARE * volume {
                    let whole = lumps.iter().fold(Solid::default(), |all, lump| all.beside(&lump.solid));
                    return Ok(Overlap::Part(Box::new(Brep::of(&whole.moved(&Frame::translation(middle))))));
                }
                // They touch, and that is all, if the facets do not say otherwise twice.
                if !sure && volume == 0.0 {
                    return Ok(Overlap::Nothing);
                }
                if !sure && !steady && before.is_some() {
                    break;
                }
                before = Some(volume);
            }
            // It can go wrong once where points nearly meet, and does every time once facets are too small.
            Err(_) if trouble.is_some() => break,
            Err(e) => trouble = Some(e),
        }
        if flat || close.chords.iter().map(|c| c.len()).sum::<usize>() > MANY {
            break;
        }
        let [Some(one), Some(two)] = [0, 1].map(|i| finer(&shapes[i], &close.chords[i])) else { break };
        now = [one, two];
    }
    if sure || steady {
        return Ok(Overlap::Thin);
    }
    let vague = || KernelError::Broken("Two round faces are too close to each other there.".into());
    Err(trouble.unwrap_or_else(vague))
}

/// The lumps that the facets of two solids have in common, but for those that have no thickness or
/// are not there on the exact faces, and how much the first of these can hold.
fn cut(a: &Solid, b: &Solid) -> Result<(Vec<Brep>, f64)> {
    let (mut out, mut lost) = (Vec::new(), 0.0);
    for lump in combine_facets(a, b, Op::Intersection)?.lumps() {
        let brep = Brep::of(&lump);
        let sides: f64 = lump.triangles().iter().map(|(t, _)| area(t.map(|v| lump.points[v as usize]))).sum();
        if lump.facet_volume().min(brep.volume) <= WELD * sides {
            lost += WELD * sides;
        } else if !only_facets(&brep) {
            out.push(brep);
        }
    }
    Ok((out, lost))
}

fn area([a, b, c]: [V3; 3]) -> f64 {
    (b - a).cross(c - a).len() * 0.5
}

/// Where the boundaries of two solids are too close to each other for their facets.
struct Close {
    /// How much volume can be there.
    doubt: f64,
    /// The sides of the round facets there, of each solid, and whether to cut one that is straight.
    chords: [FxMap<[u64; 6], bool>; 2],
}

fn close(a: &Shape, b: &Shape) -> Close {
    // How far a facet is from its face. One of a flat face can only end short of a round one.
    let slack = |shape: &Shape, piece: &Piece| match piece.on {
        On::Face(f) if !shape.brep.surface(f as usize).is_plane() => piece.slack,
        _ => 0.0,
    };
    // How far apart the two can be, for every round facet there.
    let mut room: [FxMap<u32, f64>; 2] = Default::default();
    let mut tasks = vec![(0, 0)];
    while let Some((i, j)) = tasks.pop() {
        let (one, two) = (&a.nodes[i as usize], &b.nodes[j as usize]);
        if apart(&one.bounds, &two.bounds).max(a.off(one, &two.bounds)).max(b.off(two, &one.bounds)) > WELD {
            continue;
        }
        match (one.below, two.below) {
            (None, None) => {
                for i in one.range.0..one.range.1 {
                    for j in two.range.0..two.range.1 {
                        let (p, q) = (&a.pieces[i as usize], &b.pieces[j as usize]);
                        if p.count < 3 || q.count < 3 || apart(&p.bounds, &q.bounds) > WELD {
                            continue;
                        }
                        let slacks = [slack(a, p), slack(b, q)];
                        let reach = slacks[0] + slacks[1] + WELD;
                        // What is missed there is under a facet of each, so two round ones share it.
                        let share = if slacks.iter().all(|s| *s > 0.0) { 0.5 * reach } else { reach };
                        let known = |side: usize, k: u32| room[side].get(&k).is_some_and(|most| *most >= share);
                        let new = [(0, i), (1, j)].map(|(side, k)| slacks[side] > 0.0 && !known(side, k));
                        if new == [false; 2] || clear(p, q, reach) || clear(q, p, reach) {
                            continue;
                        }
                        let [x, y] = between(p, q);
                        if x.dist(y) > reach {
                            continue;
                        }
                        for (side, k) in [i, j].into_iter().enumerate().filter(|(side, _)| new[*side]) {
                            room[side].insert(k, share);
                        }
                    }
                }
            }
            (Some(below), other) if other.is_none() || one.bounds.size() >= two.bounds.size() => {
                tasks.extend(below.map(|i| (i, j)));
            }
            (_, Some(below)) => tasks.extend(below.map(|j| (i, j))),
            (Some(_), None) => {}
        }
    }
    let mut out = Close { doubt: 0.0, chords: Default::default() };
    for (side, shape) in [a, b].into_iter().enumerate() {
        for (k, room) in &room[side] {
            let [p, q, r] = shape.pieces[*k as usize].points;
            out.doubt += area([p, q, r]) * room;
            let sides = [(p, q), (q, r), (r, p)];
            let least = sides.iter().map(|(s, t)| s.dist(*t)).fold(f64::INFINITY, f64::min);
            for (s, t) in sides {
                *out.chords[side].entry(chord_key(s, t)).or_default() |= s.dist(t) > 8.0 * least;
            }
        }
    }
    out
}

/// Whether a triangle is further than this from the plane of another.
fn clear(plane: &Piece, other: &Piece, room: f64) -> bool {
    let [a, b, c] = plane.points;
    let n = (b - a).cross(c - a).unit();
    let heights = other.points.map(|p| (p - a).dot(n));
    heights.iter().all(|h| *h > room) || heights.iter().all(|h| *h < -room)
}

/// Two solids with their facets made smaller where the boundaries are too close to each other for them.
/// None if there is no such place, or too much of it, or no way to do so.
pub(crate) fn closer(solids: &[Solid; 2]) -> Option<[Solid; 2]> {
    let shapes = solids.each_ref().map(|solid| Shape::new(Arc::new(Brep::traced(solid).0), Extent::Whole));
    let chords = close(&shapes[0], &shapes[1]).chords;
    let count = chords.iter().map(|c| c.len()).sum::<usize>();
    let finer = |i: usize| if chords[i].is_empty() { Some(solids[i].clone()) } else { finer(&shapes[i], &chords[i]) };
    if !(1..=MANY).contains(&count) {
        return None;
    }
    Some([finer(0)?, finer(1)?])
}

/// A triangle of a round facet, and the number of that facet.
type Triangle = ([u32; 3], u32);

/// The solid with some sides of its facets cut in half, and the halves on the exact faces. Beside the edge of
/// a face a narrow triangle would fold over, as the edge ends up past its other sides. Then it shares the
/// place with the one beside it in another way, or its sides stay whole. None if neither helps.
fn finer(shape: &Shape, chords: &FxMap<[u64; 6], bool>) -> Option<Solid> {
    let solid = &shape.brep.solid;
    let mut parts: Vec<Triangle> = solid.triangles();
    parts.retain(|(_, i)| !solid.faces[solid.facets[*i as usize].face as usize].surface.is_plane());
    let (mut whole, mut gone) = (BTreeSet::new(), BTreeSet::new());
    for _ in 0..FLIPS {
        let (out, folded) = halved(shape, chords, &parts, &whole);
        if folded.is_empty() {
            return Some(out);
        }
        for i in flip(shape, &mut parts, &folded, &mut gone) {
            whole.extend(sides(parts[i].0).map(|(a, b, _)| edge_key(a, b)));
        }
    }
    None
}

/// Whether a triangle lies the way its face does.
fn upright(solid: &Solid, [p, q, r]: [V3; 3], face: u32) -> bool {
    let face = &solid.faces[face as usize];
    let along = (q - p).cross(r - p).dot(face.surface.normal((p + q + r) * (1.0 / 3.0)));
    if face.flip { along <= 0.0 } else { along >= 0.0 }
}

/// The sides of a triangle, each with the corner across.
fn sides([a, b, c]: [u32; 3]) -> [(u32, u32, u32); 3] {
    [(a, b, c), (b, c, a), (c, a, b)]
}

/// Whether a side is not on an edge of its face.
fn is_inside(shape: &Shape, (a, b, _): &(u32, u32, u32)) -> bool {
    let [p, q] = [a, b].map(|v| shape.brep.solid.points[*v as usize]);
    !shape.middles.contains_key(&chord_key(p, q))
}

/// Divides what each of some triangles has together with the one beyond its longest side inside of the face
/// in the other way, if the side that takes has not `gone` by this before. Gives those where that cannot be.
fn flip(shape: &Shape, parts: &mut [Triangle], folded: &[usize], gone: &mut BTreeSet<(u32, u32)>) -> Vec<usize> {
    let solid = &shape.brep.solid;
    let at = |v: u32| solid.points[v as usize];
    let mut beside: FxMap<(u32, u32), usize> = FxMap::default();
    for (i, (t, _)) in parts.iter().enumerate() {
        beside.extend(sides(*t).map(|(a, b, _)| ((a, b), i)));
    }
    let mut done = BTreeSet::new();
    let mut turn = |i: usize| {
        let (t, facet) = parts[i];
        let face = solid.facets[facet as usize].face;
        let inside = sides(t).into_iter().filter(|side| is_inside(shape, side));
        let longest = inside.max_by(|x, y| at(x.0).dist(at(x.1)).total_cmp(&at(y.0).dist(at(y.1))));
        let (a, b, c) = longest?;
        let j = *beside.get(&(b, a)).filter(|&&j| solid.facets[parts[j].1 as usize].face == face)?;
        // One of the two can have changed in this round. It gets another turn.
        if done.contains(&i) || done.contains(&j) {
            return Some(());
        }
        let d = *parts[j].0.iter().find(|v| ![a, b].contains(v))?;
        let new = [[a, d, c], [d, b, c]];
        (!gone.contains(&edge_key(c, d)) && new.iter().all(|t| upright(solid, t.map(at), face))).then(|| {
            gone.insert(edge_key(a, b));
            (parts[i].0, parts[j].0) = (new[0], new[1]);
            done.extend([i, j]);
        })
    };
    folded.iter().copied().filter(|&i| turn(i).is_none()).collect()
}

/// The solid with the sides in half, and which of the parts are folded over by that.
fn halved(
    shape: &Shape,
    chords: &FxMap<[u64; 6], bool>,
    parts: &[Triangle],
    whole: &BTreeSet<(u32, u32)>,
) -> (Solid, Vec<usize>) {
    let solid = &shape.brep.solid;
    let mut out = solid.clone();
    let mut halves: FxMap<(u32, u32), Option<u32>> = FxMap::default();
    let mut half = |a: u32, b: u32, surface: &Surface| {
        *halves.entry(edge_key(a, b)).or_insert_with(|| {
            if whole.contains(&edge_key(a, b)) {
                return None;
            }
            let (p, q) = (out.points[a as usize], out.points[b as usize]);
            let (key, middle) = (chord_key(p, q), p.lerp(q, 0.5));
            let straight = *chords.get(&key).filter(|_| p.dist(q) > 100.0 * WELD)?;
            let on = shape.middles.get(&key).copied().unwrap_or_else(|| surface.project(middle));
            (straight || on.dist(middle) > 1e-10).then(|| {
                out.points.push(on);
                out.points.len() as u32 - 1
            })
        })
    };
    let mut facets = Vec::with_capacity(out.facets.len());
    // The round faces first, which know where the halves are.
    for (i, &(t, facet)) in parts.iter().enumerate() {
        let surface = &solid.faces[solid.facets[facet as usize].face as usize].surface;
        let mut ring = Vec::with_capacity(6);
        for k in 0..3 {
            ring.push((t[k], true));
            ring.extend(half(t[k], t[(k + 1) % 3], surface).map(|v| (v, false)));
        }
        // The corner with the most halves beside it goes, until there is a triangle left.
        while ring.len() > 3 {
            let n = ring.len();
            let halves = |k: usize| [k + 1, k + n - 1].iter().filter(|&&i| !ring[i % n].1).count();
            let k = (0..n).filter(|&k| ring[k].1).max_by_key(|&k| halves(k)).unwrap_or(0);
            facets.push(([ring[(k + n - 1) % n].0, ring[k].0, ring[(k + 1) % n].0], i));
            ring.remove(k);
        }
        facets.push(([ring[0].0, ring[1].0, ring[2].0], i));
    }
    let flat = solid.facets.iter().filter(|f| solid.faces[f.face as usize].surface.is_plane()).map(|facet| {
        let surface = &solid.faces[facet.face as usize].surface;
        let mut loops = facet.loops.clone();
        for points in &mut loops {
            let sides = (0..points.len()).map(|k| (points[k], points[(k + 1) % points.len()]));
            *points = sides.flat_map(|(a, b)| [Some(a), half(a, b, surface)]).flatten().collect();
        }
        Facet { loops, ..facet.clone() }
    });
    let flat: Vec<Facet> = flat.collect();
    out.facets = flat;
    let mut folded = Vec::new();
    for (t, i) in facets {
        let old = &solid.facets[parts[i].1 as usize];
        let [p, q, r] = t.map(|v| out.points[v as usize]);
        if !upright(solid, [p, q, r], old.face)
            && upright(solid, parts[i].0.map(|v| solid.points[v as usize]), old.face)
        {
            folded.push(i);
        }
        out.facets.push(Facet { flat: Flat::through(p, (q - p).cross(r - p)), loops: vec![t.to_vec()], ..*old });
    }
    folded.dedup();
    (out, folded)
}

/// Whether the facets overlap where the exact faces do not, as those of a shaft that is turned in a
/// narrow bore: what is on the one solid's faces is outside of the other's.
fn only_facets(lump: &Brep) -> bool {
    let faces = |name: &'static str| (0..lump.faces.len()).filter(move |f| &**lump.label(*f) == name);
    let outside = |own: &'static str, other: &'static str| {
        faces(own).all(|f| {
            lump.faces[f].facets.iter().all(|&i| {
                let facet = &lump.solid.facets[i as usize];
                let corners = facet.loops[0].iter().map(|&v| lump.solid.points[v as usize]);
                let middle = corners.fold(V3::ZERO, |sum, p| sum + p) * (1.0 / facet.loops[0].len() as f64);
                let p = lump.surface(f).project(middle);
                faces(other).any(|g| {
                    let surface = lump.surface(g);
                    surface.dist(p) * surface.normal(p).dot(lump.normal(g, p)) > SLIP
                })
            })
        })
    };
    outside(ONE, TWO) && outside(TWO, ONE)
}

/// Whether the boundaries of two solids go through each other somewhere at a round face, instead of
/// only touching there.
fn crosses(a: &Shape, b: &Shape) -> bool {
    const APART: f64 = 1e-5;
    let round = |shape: &Shape, on: On| shape.faces(on).iter().any(|&f| !shape.brep.surface(f as usize).is_plane());
    // Two edges, or a corner, say nothing about it, and flat faces are cut exactly.
    let counts = |on_a: On, on_b: On| {
        let faces = matches!((on_a, on_b), (On::Face(_), On::Face(_) | On::Edge(_)) | (On::Edge(_), On::Face(_)));
        faces && (round(a, on_a) || round(b, on_b))
    };
    let within = |shape: &Shape, on: On, p: V3, slope: f64| match on {
        On::Corner => false,
        On::Edge(e) => {
            let edge = &shape.brep.edges[e as usize];
            edge.closed() || edge.vertices.iter().all(|v| shape.brep.vertices[*v as usize].dist(p) > APART)
        }
        On::Face(f) => {
            // A tip has no edge. What only touches it is within `SLIP` for this far.
            let tip = match *shape.brep.surface(f as usize) {
                Surface::Cone { o, axis, .. } | Surface::Torus { o, axis, .. } => {
                    (p - o).cross(axis).len() < 10.0 * SLIP / slope
                }
                _ => false,
            };
            let mut edges = shape.brep.faces[f as usize].loops.iter().flatten();
            !tip && edges.all(|(e, _)| shape.brep.edges[*e as usize].distance(p) > APART)
        }
    };
    let mut found = false;
    search(a, b, SLIP, counts, |on_a, on_b, p, q| {
        let normal = |shape: &Shape, f: u32| shape.brep.normal(f as usize, p);
        let slope = match (on_a, on_b) {
            (On::Face(f), On::Face(g)) => normal(a, f).cross(normal(b, g)).len(),
            (On::Edge(e), On::Face(g)) => curve(&a.brep, e).ways(p)[0].0.dot(normal(b, g)).abs(),
            (On::Face(f), On::Edge(e)) => curve(&b.brep, e).ways(q)[0].0.dot(normal(a, f)).abs(),
            _ => 0.0,
        };
        found = slope > 1e-3 && within(a, on_a, p, slope) && within(b, on_b, q, slope);
        if found { f64::NEG_INFINITY } else { SLIP }
    });
    found
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::boolean::combine;
    use crate::clearance::tests::{at, ball, common, cone, cuboid, far, ring, rod, tilted};
    use crate::{Registry, v3};

    /// The volume two have in common, whichever way they lie.
    #[track_caller]
    fn check(a: &Solid, b: &Solid, wanted: f64) {
        for turn in [0.0, 1.1] {
            let there = Frame::rotation(v3(3.0, -1.0, 2.0), v3(0.3, 1.0, -0.5), turn);
            let got = common(&a.moved(&there), &b.moved(&there)).expect("they overlap").expect("it can be told");
            assert!((got - wanted).abs() < 1e-8 * wanted + 1e-12, "{got} is not {wanted}");
        }
    }

    /// The area between a circle and a line that is `depth` inside of it.
    fn segment(r: f64, depth: f64) -> f64 {
        let h = r - depth;
        r * r * (h / r).acos() - h * (r * r - h * h).sqrt()
    }

    #[test]
    fn what_only_touches() {
        let common = |a: &Solid, b: &Solid| {
            let there = Frame::rotation(v3(3.0, -1.0, 2.0), v3(0.3, 1.0, -0.5), 1.1);
            let (a, b) = (&a.moved(&there), &b.moved(&there));
            assert_eq!(far(a, b).distance, 0.0);
            common(a, b)
        };
        let (unit, pole) = (cuboid(V3::ZERO, v3(1.0, 1.0, 1.0)), rod(1.0, 0.0, 2.0));
        assert_eq!(common(&unit, &at(&unit, 1.0, 0.5, 0.5)), None);
        assert_eq!(common(&unit, &at(&unit, 1.0, 1.0, 0.5)), None);
        assert_eq!(common(&unit, &at(&unit, 1.0, 1.0, 1.0)), None);
        assert_eq!(common(&pole, &at(&pole, 2.0, 0.0, 0.0)), None);
        assert_eq!(common(&pole, &at(&pole, 0.0, 0.0, 2.0)), None);
        assert_eq!(common(&ball(1.0), &at(&unit, -0.5, -0.5, 1.0)), None);
    }

    #[test]
    fn volumes_that_can_be_worked_out_by_hand() {
        let (unit, pole) = (cuboid(V3::ZERO, v3(1.0, 1.0, 1.0)), rod(1.0, 0.0, 2.0));
        let plate = cuboid(v3(-3.0, -3.0, -1.0), v3(3.0, 3.0, 0.0));
        check(&unit, &at(&unit, 0.75, 0.5, 0.5), 0.0625);
        // A ball that is in a plate to its middle, or hardly; two balls, and two rods side by side.
        for depth in [1.0, 0.01, 0.0005] {
            check(&plate, &at(&ball(1.0), 0.0, 0.0, 1.0 - depth), PI * depth * depth * (1.0 - depth / 3.0));
            let cap = PI * depth * depth / 4.0 * (1.0 - depth / 6.0);
            check(&ball(1.0), &at(&ball(1.0), 1.2 - 0.6 * depth, 0.0, 1.6 - 0.8 * depth), 2.0 * cap);
            check(&pole, &at(&pole, 2.0 - depth, 0.0, 0.0), 4.0 * segment(1.0, depth / 2.0));
        }
        // A shaft pressed into a bore that is a little too narrow, whichever way their facets lie.
        let bored =
            combine(&cuboid(v3(-2.0, -2.0, 0.0), v3(2.0, 2.0, 3.0)), &rod(1.0, -1.0, 4.0), Op::Difference).unwrap();
        for turn in [0.0, PI / 72.0] {
            check(&bored, &tilted(&rod(1.002, 0.5, 2.5), V3::Z, turn), 2.0 * PI * (1.002 * 1.002 - 1.0));
        }
    }

    /// The roller is in the plate by less than its facets are off, and one place where more is does not
    /// hide that.
    #[test]
    fn a_roller_with_a_key() {
        let plate = cuboid(v3(-15.0, -15.0, -1.0), v3(15.0, 15.0, 0.0));
        let key = cuboid(v3(-0.05, -10.05, 1.0), v3(0.05, -9.5, 1.1));
        let below = 0.1 * 10.05 - (0.05 * (100.0_f64 - 0.0025).sqrt() + 100.0 * 0.005_f64.asin());
        for turn in 0..3 {
            let round = tilted(&rod(10.0, 0.0, 4.0), V3::Z, f64::from(turn) * PI / 144.0);
            let lying = tilted(&combine(&round, &key, Op::Union).unwrap(), V3::X, PI / 2.0);
            check(&plate, &at(&lying, 0.3, 2.0, 10.0 - 0.008), 4.0 * segment(10.0, 0.008) + 0.1 * below);
        }
    }

    /// Far from the origin there are fewer digits to tell it by.
    #[test]
    fn a_cube_on_its_corner_far_away() {
        let plate = cuboid(v3(-3.0, -3.0, -1.0), v3(3.0, 3.0, 0.0));
        let corner = tilted(&cuboid(V3::ZERO, v3(1.0, 1.0, 1.0)), v3(1.0, -1.0, 0.0), (1.0 / 3f64.sqrt()).acos());
        for (away, depth) in [(0.0, 1e-4), (100.0, 1e-3), (1000.0, 1e-2), (1000.0, 1e-3), (1000.0, 1e-4)] {
            let there = Frame::translation(v3(0.6, 0.64, 0.48) * away).then(&Frame::rotation(V3::ZERO, V3::Y, 0.7));
            let got = common(&plate.moved(&there), &at(&corner, 0.0, 0.0, -depth).moved(&there));
            let share = got.unwrap().unwrap() / (3f64.sqrt() / 2.0 * depth.powi(3));
            assert!((share - 1.0).abs() < 1e-6, "{share} at {away}, {depth} deep");
        }
    }

    /// Too thin for facets: that they overlap is all there is to say.
    #[test]
    fn too_thin_to_measure() {
        let pole = rod(1.0, 0.0, 2.0);
        assert_eq!(common(&pole, &at(&pole, 1.99999, 0.0, 0.0)), Some(None));
        let bored = cuboid(v3(-2.0, -2.0, 0.0), v3(2.0, 2.0, 3.0));
        let bored = combine(&bored, &rod(1.0, -1.0, 4.0), Op::Difference).unwrap();
        assert_eq!(common(&bored, &rod(1.00001, 0.5, 2.5)), Some(None));
    }

    /// A tip under a round face can be outside of its facets, and is inside all the same.
    #[test]
    fn a_tip_under_a_round_face_overlaps() {
        let spike = tilted(&at(&cone(&mut Registry::default(), 0.5, 1.0), 0.0, 0.0, -1.0), V3::X, PI);
        let donut = ring(&mut Registry::default(), 3.0, 1.0);
        for i in 0..24 {
            // From outside, at places all over the round faces.
            let (round, up) = (f64::from(i) * 0.7, 0.4 + f64::from(i) * 0.031);
            let out = v3(round.cos() * up.cos(), round.sin() * up.cos(), up.sin());
            let ring = v3(round.cos(), round.sin(), 0.0) * 3.0;
            for (solid, centre) in [(&ball(1.0), V3::ZERO), (&donut, ring)] {
                let over = |depth: f64| spike.moved(&Frame::from_normal(centre + out * (1.0 - depth), out));
                for depth in [0.0007, 0.00003] {
                    assert_eq!(far(solid, &over(depth)).distance, 0.0, "{i}");
                    assert_eq!(common(solid, &over(depth)), Some(None), "{i}");
                }
                assert!((far(solid, &over(-0.0007)).distance - 0.0007).abs() < 1e-11, "{i}");
                assert_eq!(common(solid, &over(-0.0007)), None, "{i}");
            }
        }
        // One that stands on a flat face touches.
        assert_eq!(common(&cuboid(v3(-2.0, -2.0, -1.0), v3(2.0, 2.0, 0.0)), &spike), None);
    }
}
