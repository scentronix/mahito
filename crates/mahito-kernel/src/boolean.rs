//! Union, difference and intersection of solids.
//!
//! Every facet is cut along the other solid's facets, the pieces are sorted into inside, outside
//! and on the other solid's boundary, and the wanted ones are put back together. Which side a
//! piece is on is decided once per connected patch, by winding number, so a near miss cannot tear
//! the result; and a result that does not close is an error, never a solid.

use std::cell::{Cell, OnceCell};

use crate::arrange::{self, Region};
use crate::brep::{Brep, Edge, holds_true, settled_points, settled_within};
use crate::graze::{closer, shared};
use crate::keep::Keep;
use crate::math::{V2, V3, WELD, v2, v3};
use crate::solid::{Bounds, Face, Facet, FxMap, KernelError, Pool, Result, Rims, Sets, Solid, edge_key, edges_of};
use crate::surface::{Flat, Surface, flatten};
use crate::tree::Tree;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Union,
    /// A union in which the faces of the two stay apart, also where one goes on level with the other.
    Attach,
    Difference,
    Intersection,
}

/// More facets than this are not worth a second try.
const HOPELESS: usize = 20_000;

/// Combines two solids. The result may be empty, or several lumps in one `Solid`.
pub fn combine(a: &Solid, b: &Solid, op: Op) -> Result<Solid> {
    if a.open.is_some() || b.open.is_some() {
        return Err(KernelError::Unsupported("Joining or cutting a surface body".into()));
    }
    if !has_free_form(a) && !has_free_form(b) {
        return combine_facets(a, b, op);
    }
    let same = shared(a, b);
    let (a, b) = same.as_ref().map_or((a, b), |[a, b]| (a, b));
    // Where faces are almost level, a corner that is as good as on the other face can still be far
    // from where they cross. Another place for the corners helps.
    for part in [0.5, 0.46, 0.55, 0.42] {
        let Some([a, b]) = closer(a, b, part) else {
            let out = combine_facets(a, b, op)?;
            return if holds_true(&out) { Ok(out) } else { Err(barely()) };
        };
        if let Some(out) = combine_facets(&a, &b, op).ok().filter(holds_true) {
            return Ok(out);
        }
        // Faces that lie all along one another are no better off with other corners.
        if a.facets.len() + b.facets.len() > HOPELESS {
            break;
        }
    }
    Err(barely())
}

fn has_free_form(solid: &Solid) -> bool {
    solid.faces.iter().any(|f| f.surface.free().is_some())
}

fn barely() -> KernelError {
    KernelError::Unsupported("A free-form face that another face only just touches".into())
}

fn combine_facets(a: &Solid, b: &Solid, op: Op) -> Result<Solid> {
    let (box_a, box_b) = (a.bounds(), b.bounds());
    if a.is_empty() || b.is_empty() || !box_a.touches(&box_b, WELD) {
        return Ok(match op {
            Op::Union | Op::Attach => a.clone().beside(b),
            Op::Difference => a.clone(),
            Op::Intersection => Solid::default(),
        });
    }

    let mut out = put_together(a, b, op);
    // Where two points are a little too far apart to be one, a cut can end between them. Seen from
    // further away they are one.
    for by in [0.25, 0.0625] {
        if matches!(out, Err(KernelError::Broken(_))) {
            let (far_a, far_b) = (scaled(a, by), scaled(b, by));
            if loses(&far_a, &far_b, WELD * by) {
                break;
            }
            out = put_together(&far_a, &far_b, op).map(|solid| scaled(&solid, 1.0 / by));
        }
    }
    let mut out = out?;
    if op != Op::Attach {
        merge_faces(&mut out, a.faces.len() as u32);
    }
    let out = out.dissolve();
    out.check()?;
    Ok(collapse(&out).unwrap_or(out))
}

/// The facets with everything as many times as large. The surfaces of the faces stay as they are.
fn scaled(solid: &Solid, by: f64) -> Solid {
    let points = solid.points.iter().map(|&p| p * by).collect();
    let flat = |f: &Facet| Flat { d: f.flat.d * by, ..f.flat };
    let facets = solid.facets.iter().map(|f| Facet { flat: flat(f), ..f.clone() }).collect();
    Solid { points, facets, faces: solid.faces.clone(), open: None }
}

/// Whether two solids have something that is lost where points this much further apart than `weld` are one:
/// a wall between a facet of each, or in one of them.
fn loses(a: &Solid, b: &Solid, weld: f64) -> bool {
    let thin = |solid: &Solid| {
        let mut pool = Pool::default();
        solid.points.iter().any(|&p| {
            let id = pool.add(p);
            pool.points[id as usize].dist(p) > weld
        })
    };
    // Each in its own pool, or the points of one would be moved to those of the other.
    let mut pools = [Pool::default(), Pool::default()];
    let (fa, fb) = (load(&mut pools[0], a), load(&mut pools[1], b));
    let within = |work: &Work, pool: &Pool, flat: &Flat, far: f64| {
        work.loops.iter().flatten().all(|&v| flat.dist(pool.points[v as usize]).abs() <= far)
    };
    thin(a)
        || thin(b)
        || pairs(&fa, &fb).into_iter().any(|(i, j)| {
            let (f, g) = (&fa[i as usize], &fb[j as usize]);
            let level = |far: f64| within(f, &pools[0], &g.flat, far) || within(g, &pools[1], &f.flat, far);
            f.flat.n.dot(g.flat.n).abs() > 0.9 && level(WELD) && !level(weld)
        })
}

/// The pieces of both that the result has, as one closed shell.
fn put_together(a: &Solid, b: &Solid, op: Op) -> Result<Solid> {
    let mut pool = Pool::default();
    let mut fa = load(&mut pool, a);
    let mut fb = load(&mut pool, b);

    for (i, j) in pairs(&fa, &fb) {
        meet(&mut fa[i as usize], &mut fb[j as usize], i, j, &mut pool);
    }

    let mut cuts: FxMap<(u32, u32), ()> = FxMap::default();
    let pieces_a = split(&fa, &mut pool, &mut cuts, false);
    let pieces_b = split(&fb, &mut pool, &mut cuts, false);
    let kinds_a = classify(&pieces_a, &fa, &fb, &cuts, b, &pool);
    let kinds_b = classify(&pieces_b, &fb, &fa, &cuts, a, &pool);
    if (has_free_form(a) || has_free_form(b))
        && goes_through([(&pieces_a, &fa, &kinds_a), (&pieces_b, &fb, &kinds_b)], &cuts, &pool)
    {
        return Err(KernelError::Broken("One solid goes through the other where no cut was found.".into()));
    }

    let mut out = Solid { points: pool.points, facets: Vec::new(), faces: a.faces.clone(), open: None };
    out.faces.extend_from_slice(&b.faces);
    for (piece, kind) in pieces_a.iter().zip(&kinds_a) {
        let keep = match op {
            Op::Union | Op::Attach => matches!(kind, Kind::Outside | Kind::Same),
            Op::Difference => matches!(kind, Kind::Outside | Kind::Opposite),
            Op::Intersection => matches!(kind, Kind::Inside | Kind::Same),
        };
        if keep {
            out.facets.push(piece.facet(&fa, 0, false));
        }
    }
    let turned = op == Op::Difference;
    for (piece, kind) in pieces_b.iter().zip(&kinds_b) {
        let keep = match op {
            Op::Union | Op::Attach => *kind == Kind::Outside,
            Op::Difference | Op::Intersection => *kind == Kind::Inside,
        };
        if keep {
            out.facets.push(piece.facet(&fb, a.faces.len() as u32, turned));
        }
    }
    // The first solid's faces outrank the second's, except in what the two have in common. Turning
    // a solid inside out turns the order of its own faces round too.
    let (first, second) = out.faces.split_at_mut(a.faces.len());
    for face in second.iter_mut().filter(|_| turned) {
        (face.flip, face.rank) = (!face.flip, -face.rank);
    }
    // The way the edges of the second solid run in the plane it was swept from does not count for what it cuts out,
    // nor for what the two have in common if the first ends in that plane too: Fusion goes by the first there.
    let first_ends = |flat: &Flat| a.facets.iter().any(|f| f.flat.is_level(flat));
    for face in second.iter_mut() {
        face.settled.take_if(|(flat, _)| turned || (op == Op::Intersection && first_ends(flat)));
    }
    let range = |faces: &[Face]| faces.iter().fold((0, 0), |(low, high), f| (low.min(f.rank), high.max(f.rank)));
    let ((low, high), (least, most)) = (range(first), range(second));
    // Where an end of one solid is all of an end of the other, the edge round it is the one both had.
    let gone = |pieces: &[Piece], kinds: &[Kind], works: &[Work]| {
        let mut gone: FxMap<u32, bool> = FxMap::default();
        for (piece, kind) in pieces.iter().zip(kinds) {
            *gone.entry(works[piece.work as usize].face).or_insert(true) &= *kind == Kind::Opposite;
        }
        gone.into_iter().filter(|(_, all)| *all).map(|(face, _)| face).min()
    };
    let joined = gone(&pieces_a, &kinds_a, &fa).filter(|_| op == Op::Union && gone(&pieces_b, &kinds_b, &fb).is_some());
    // The second solid takes the place of that end there, so it is over the sides if the end was.
    let over = op == Op::Intersection || joined.is_some_and(|end| outranks(a, end));
    let shift = match op {
        // Pieces of a sheet have ranks that count between them too.
        Op::Attach => 0,
        _ if over => high + 1 - least,
        _ => low - 1 - most,
    };
    second.iter_mut().for_each(|f| f.rank += shift);
    mend(&mut out);
    out.check()?;
    Ok(out)
}

/// Whether a face has a higher rank than one it shares an edge with.
fn outranks(solid: &Solid, face: u32) -> bool {
    let edges = |facet: &Facet| -> Vec<(u32, u32)> {
        let around = |l: &Vec<u32>| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).collect::<Vec<_>>();
        facet.loops.iter().flat_map(around).collect()
    };
    let (own, others): (Vec<&Facet>, Vec<&Facet>) = solid.facets.iter().partition(|f| f.face == face);
    let own: FxMap<(u32, u32), ()> = own.into_iter().flat_map(edges).map(|(a, b)| ((b, a), ())).collect();
    let rank = |face: u32| solid.faces[face as usize].rank;
    let beside = |f: &&Facet| edges(f).iter().any(|edge| own.contains_key(edge));
    others.into_iter().filter(beside).any(|f| rank(face) > rank(f.face))
}

/// The union of solids that come one after the other: to the last bit what [`combine`] makes of them
/// one at a time. But a solid clear of all that is there only has itself gone over, so that hundreds of
/// holes do not each go through all those before them.
#[derive(Default)]
pub struct United {
    pub(crate) whole: Solid,
    /// Boxes around the parts of the whole, with nothing between them. They may be too tight, unless `ready`.
    boxes: Vec<Bounds>,
    bounds: Option<Bounds>,
    /// Going over the whole once more changes nothing, now or with more beside it.
    pub(crate) ready: bool,
}

impl United {
    pub fn add(&mut self, part: &Solid) -> Result<()> {
        let (bounds, own) = (self.bounds.unwrap_or(Bounds::EMPTY), part.bounds());
        let far = self.whole.is_empty() || part.is_empty() || !bounds.touches(&own, WELD);
        if !far && self.set_beside(part, own) {
            return Ok(());
        }
        self.whole =
            if far { std::mem::take(&mut self.whole).beside(part) } else { combine(&self.whole, part, Op::Union)? };
        self.boxes.push(own);
        self.bounds = Some(self.whole.bounds());
        self.ready = false;
        Ok(())
    }

    pub fn finish(self) -> Solid {
        self.whole
    }

    /// What `combine` does where the box of the whole touches that of the part, but nothing in it does.
    /// If that is not so, or not for sure, nothing is done.
    fn set_beside(&mut self, part: &Solid, own: Bounds) -> bool {
        let clear = |boxes: &[Bounds], own: &Bounds| boxes.iter().all(|b| !b.touches(own, APART));
        if self.boxes.len() < FEW || !clear(&self.boxes, &own) {
            return false;
        }
        let ranks = |faces: &[Face]| faces.iter().fold((0, 0), |(low, high), f| (low.min(f.rank), high.max(f.rank)));
        let shift = ranks(&self.whole.faces).0 - 1 - ranks(&part.faces).1;
        let Some(mut part) = gone_over(part) else { return false };
        let mut whole = None;
        if !self.ready {
            whole = gone_over(&self.whole);
            let Some(whole) = &whole else { return false };
            self.boxes = boxes(whole);
        }
        if !boxes(&part).iter().all(|own| clear(&self.boxes, own)) {
            return false;
        }
        part.faces.iter_mut().for_each(|f| f.rank += shift);
        self.boxes.extend(boxes(&part));
        self.bounds = self.bounds.map(|b| b.join(&part.bounds()));
        self.whole = whole.unwrap_or_else(|| std::mem::take(&mut self.whole)).beside(&part);
        self.ready = true;
        true
    }
}

/// With fewer solids than this, the booleans take less time than making sure that they are not needed.
const FEW: usize = 8;

/// How far apart solids are that cannot have an effect on one another. Far more than what points are
/// moved by, or taken for one.
const APART: f64 = 100.0 * WELD;

/// What `combine` leaves of a solid when the other is clear of it. None if once is not enough, or if it
/// has places that depend on more than what is near.
fn gone_over(solid: &Solid) -> Option<Solid> {
    // Facets of these are made smaller for what is only close.
    if has_free_form(solid) {
        return None;
    }
    let once = |solid: &Solid| {
        let mut pool = Pool::default();
        let works = load(&mut pool, solid);
        let facets =
            works.into_iter().map(|w| Facet { flat: w.flat, loops: w.loops, face: w.face, at: w.at }).collect();
        let out = Solid { points: pool.points, facets, faces: solid.faces.clone(), open: None };
        // Facets that become one begin at a point that depends on how all points are numbered.
        if out.check().is_err() || out.level_neighbours().is_some() {
            return None;
        }
        let out = out.dissolve();
        // How far a point may settle depends on the number of facets, up to twenty.
        let settled = out.facets.len() >= 20 || settled_points(&out) == settled_within(&out, 1.0);
        (out.check().is_ok() && settled && collapse(&out).is_none()).then_some(out)
    };
    let out = once(solid)?;
    once(&out).is_some_and(|again| again.is_exactly(&out)).then_some(out)
}

/// A box around each connected part, with where its points are exactly.
fn boxes(solid: &Solid) -> Vec<Bounds> {
    let exact = settled_points(solid);
    let mut sets = Sets::new(solid.points.len());
    for facet in &solid.facets {
        facet.loops.iter().flatten().for_each(|&v| sets.join(facet.loops[0][0], v));
    }
    let mut found: FxMap<u32, Bounds> = FxMap::default();
    for (v, (p, q)) in solid.points.iter().zip(&exact).enumerate() {
        let bounds = found.entry(sets.find(v as u32)).or_insert(Bounds::EMPTY);
        *bounds = bounds.join(&Bounds::of([*p, *q].into_iter()));
    }
    found.into_values().collect()
}

/// Takes away what has no width. Where a curved face was cut, its facets end a chord's height from
/// where the edge really is. Something that was drawn to that edge leaves a sliver then. Its points
/// have the same exact place, so they are made one.
fn collapse(solid: &Solid) -> Option<Solid> {
    let exact = settled_points(solid);
    let mut used = vec![false; exact.len()];
    solid.facets.iter().flat_map(|f| f.loops.iter().flatten()).for_each(|&v| used[v as usize] = true);
    let mut pool = Pool::default();
    let mut firsts: Vec<u32> = Vec::new();
    let mut one: Vec<u32> = (0..exact.len() as u32).collect();
    let mut points = solid.points.clone();
    for (i, p) in exact.iter().enumerate().filter(|(i, _)| used[*i]) {
        let id = pool.add(*p) as usize;
        match firsts.get(id) {
            None => firsts.push(i as u32),
            Some(&first) => {
                one[i] = first;
                points[first as usize] = *p;
            }
        }
    }
    if one.iter().enumerate().all(|(i, &to)| i == to as usize) {
        return None;
    }
    let (facets, faces) = (Vec::with_capacity(solid.facets.len()), solid.faces.clone());
    let mut out = Solid { points, facets, faces, open: None };
    for facet in &solid.facets {
        let mut loops = facet.loops.iter().map(|l| ring(l.iter().map(|&v| one[v as usize]))).filter(|l| l.len() > 2);
        if let Some(outer) = loops.next() {
            let loops = std::iter::once(outer).chain(loops).collect();
            out.facets.push(Facet { loops, ..facet.clone() });
        }
    }
    let out = out.dissolve().unbent();
    (out.check().is_ok() && !out.facets.is_empty()).then_some(out)
}

/// A loop without the points it has twice in a row.
pub(crate) fn ring(points: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut out: Vec<u32> = points.collect();
    out.dedup();
    while out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
}

/// The pairs of facets of a solid that cross, with where they do.
fn tangles(pool: &mut Pool, works: &mut [Work]) -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    let mut own: FxMap<(u32, (u32, u32)), ()> = FxMap::default();
    for (i, work) in works.iter().enumerate() {
        own.extend(edges_of(&work.loops).map(|(p, q)| ((i as u32, edge_key(p, q)), ())));
    }
    for (i, j) in pairs(works, works).into_iter().filter(|(i, j)| i < j) {
        let (head, tail) = works.split_at_mut(j as usize);
        let (a, b) = (&mut head[i as usize], &mut tail[0]);
        let seen = (a.segments.len(), b.segments.len());
        meet(a, b, i, j, pool);
        // Two facets that share an edge meet there as they should.
        let apart = |&(p, q): &(u32, u32)| [i, j].iter().any(|&w| !own.contains_key(&(w, edge_key(p, q))));
        for (list, from) in [(&mut a.segments, seen.0), (&mut b.segments, seen.1)] {
            let new = list.split_off(from);
            list.extend(new.into_iter().filter(apart));
        }
        if a.segments.len() > seen.0 || b.segments.len() > seen.1 {
            found.push((i, j));
        }
    }
    found
}

/// The pairs of faces of a solid whose facets cross.
pub fn crossed(solid: &Solid) -> Vec<[u32; 2]> {
    let mut pool = Pool::default();
    let mut works = load(&mut pool, solid);
    let of = |i: u32| solid.facets[i as usize].face;
    tangles(&mut pool, &mut works).into_iter().map(|(i, j)| [of(i), of(j)]).collect()
}

/// Takes the tangles out of a shell whose faces were moved past one another: what is left is the
/// boundary of what it goes round once or more, in the right direction. None if there are none.
pub fn untangle(solid: &Solid) -> Result<Option<Solid>> {
    let mut pool = Pool::default();
    let mut works = load(&mut pool, solid);
    tangles(&mut pool, &mut works);
    let mut cuts: FxMap<(u32, u32), ()> = FxMap::default();
    let pieces = split(&works, &mut pool, &mut cuts, true);
    if cuts.is_empty() {
        return Ok(None);
    }
    let mut sets = patches(&pieces, &cuts);
    let mut speaker: FxMap<u32, (f64, u32)> = FxMap::default();
    for (i, piece) in pieces.iter().enumerate() {
        let area = piece.area(&works, &pool);
        let entry = speaker.entry(sets.find(i as u32)).or_insert((area, i as u32));
        if area > entry.0 {
            *entry = (area, i as u32);
        }
    }
    let kept: FxMap<u32, bool> = speaker
        .into_iter()
        .map(|(root, (_, i))| {
            let piece = &pieces[i as usize];
            let n = works[piece.work as usize].flat.n * (WELD * 20.0);
            let edge = piece.middle(&works, &pool).is_some_and(|p| solid.contains(p - n) && !solid.contains(p + n));
            (root, edge)
        })
        .collect();
    let mut out = Solid { points: pool.points, facets: Vec::new(), faces: solid.faces.clone(), open: None };
    let mut taken: FxMap<Vec<u32>, ()> = FxMap::default();
    for (i, piece) in pieces.iter().enumerate() {
        // Where two faces came to lie on one another, one of them is enough.
        let mut around: Vec<u32> = piece.region.loops().flatten().copied().collect();
        around.sort_unstable();
        if kept[&sets.find(i as u32)] && taken.insert(around, ()).is_none() {
            out.facets.push(piece.facet(&works, 0, false));
        }
    }
    mend(&mut out);
    out.check()?;
    let out = out.dissolve();
    out.check()?;
    Ok(Some(out))
}

/// Whether facets of a solid run through each other anywhere but where they meet at an edge.
pub(crate) fn crosses_itself(solid: &Solid) -> bool {
    let mut pool = Pool::default();
    let mut works = load(&mut pool, solid);
    let own: Vec<Vec<(u32, u32)>> =
        works.iter().map(|w| edges_of(&w.loops).map(|(p, q)| edge_key(p, q)).collect()).collect();
    for (i, j) in pairs(&works, &works).into_iter().filter(|(i, j)| i < j) {
        let (head, tail) = works.split_at_mut(j as usize);
        let (a, b) = (&mut head[i as usize], &mut tail[0]);
        meet(a, b, i, j, &mut pool);
        let level = !a.level.is_empty();
        let through = a.segments.iter().any(|&(p, q)| {
            let key = edge_key(p, q);
            !own[i as usize].contains(&key) && !own[j as usize].contains(&key)
        });
        if through && !level {
            return true;
        }
        for work in [a, b] {
            work.segments.clear();
            work.level.clear();
        }
    }
    false
}

/// The facets of a solid with their corners in the pool.
fn load(pool: &mut Pool, solid: &Solid) -> Vec<Work> {
    let ids: Vec<u32> = solid.points.iter().map(|&p| pool.add(p)).collect();
    let facets = solid.facets.iter();
    facets
        .filter_map(|f| {
            let loops: Vec<Vec<u32>> =
                f.loops.iter().map(|l| ring(l.iter().map(|&v| ids[v as usize]))).filter(|l| l.len() > 2).collect();
            (!loops.is_empty()).then(|| Work::new(f, loops, &pool.points))
        })
        .collect()
}

/// A facet being cut.
struct Work {
    flat: Flat,
    axes: (V3, V3),
    loops: Vec<Vec<u32>>,
    /// The edges of the loops, in order.
    sides: Vec<Side>,
    /// The least and the greatest height of the points along the normal: the same but for rounding.
    depth: (f64, f64),
    /// Finds sides where there are many: their boxes, seen along the axes and the normal. Most
    /// facets are never asked, so it is made when one is.
    tree: OnceCell<Tree>,
    face: u32,
    at: V2,
    bounds: Bounds,
    /// Where the other solid's facets cross this one.
    segments: Vec<(u32, u32)>,
    /// The other solid's facets in this one's plane, and whether they face the same way.
    level: Vec<(u32, bool)>,
}

/// An edge of a facet: its points, and where they are in the facet's plane.
struct Side {
    ends: (u32, u32),
    a: V2,
    b: V2,
}

/// With fewer sides than this, looking at each is quicker than a tree.
const MANY: usize = 24;

impl Work {
    fn new(facet: &Facet, loops: Vec<Vec<u32>>, points: &[V3]) -> Work {
        let axes = facet.flat.axes();
        let at = |v: u32| flatten(axes, points[v as usize]);
        let sides: Vec<Side> = edges_of(&loops).map(|(p, q)| Side { ends: (p, q), a: at(p), b: at(q) }).collect();
        let heights = loops.iter().flatten().map(|&v| facet.flat.n.dot(points[v as usize]));
        let depth = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), h| (low.min(h), high.max(h)));
        Work {
            flat: facet.flat,
            axes,
            sides,
            depth,
            tree: OnceCell::new(),
            face: facet.face,
            at: facet.at,
            bounds: Bounds::of(loops[0].iter().map(|&v| points[v as usize])),
            loops,
            segments: Vec::new(),
            level: Vec::new(),
        }
    }

    /// Hands the sides to `each`, or with many of them, those in boxes that `into` lets through.
    fn visit(&self, into: impl FnMut(&Bounds) -> bool, mut each: impl FnMut(u32, &Side)) {
        if self.sides.len() < MANY {
            self.sides.iter().enumerate().for_each(|(i, side)| each(i as u32, side));
            return;
        }
        let (low, high) = self.depth;
        let round = |s: &Side| Bounds::of([v3(s.a.x, s.a.y, low), v3(s.b.x, s.b.y, high)].into_iter());
        let tree = self.tree.get_or_init(|| Tree::new(&self.sides.iter().map(round).collect::<Vec<_>>()));
        tree.visit(into, |i| each(i, &self.sides[i as usize]));
    }

    fn inside(&self, q: V2) -> bool {
        let mut odd = false;
        // The slack is for rounding in where a side is met.
        let right = |b: &Bounds| b.min.y <= q.y && q.y <= b.max.y && q.x <= b.max.x + WELD;
        self.visit(right, |_, s| odd ^= arrange::right_of(q, s.a, s.b));
        odd
    }

    fn covers(&self, p: V3) -> bool {
        let q = flatten(self.axes, p);
        if self.inside(q) {
            return true;
        }
        let slack = 2.0 * WELD;
        let close = |b: &Bounds| {
            b.min.x - slack <= q.x && q.x <= b.max.x + slack && b.min.y - slack <= q.y && q.y <= b.max.y + slack
        };
        let mut near = false;
        self.visit(close, |_, s| near = near || arrange::segment_distance(q, s.a, s.b) <= WELD);
        near
    }

    /// Where the sides reach or cross a plane: each side's number with the heights of its ends,
    /// in order. None when the whole facet is on one side of the plane.
    fn reach(&self, flat: &Flat, pool: &Pool) -> Option<Vec<(u32, f64, f64)>> {
        let (above, below, on) = (Cell::new(false), Cell::new(false), Cell::new(false));
        let n = v3(self.axes.0.dot(flat.n), self.axes.1.dot(flat.n), self.flat.n.dot(flat.n));
        // A box clear of the plane is above or below it with all that is in it.
        let into = |b: &Bounds| {
            let (middle, half) = (n.dot(b.centre()) - flat.d, (b.max - b.min) * 0.5);
            let most = n.x.abs() * half.x + n.y.abs() * half.y + n.z.abs() * half.z + 2.0 * WELD;
            above.set(above.get() || middle > most);
            below.set(below.get() || middle < -most);
            middle.abs() <= most
        };
        let mut out = Vec::new();
        self.visit(into, |i, side| {
            let (from, to) = (height(flat, side.ends.0, pool), height(flat, side.ends.1, pool));
            let seen = if from > 0.0 {
                &above
            } else if from < 0.0 {
                &below
            } else {
                &on
            };
            seen.set(true);
            if from == 0.0 || from * to < 0.0 {
                out.push((i, from, to));
            }
        });
        if !on.get() && !(above.get() && below.get()) {
            return None;
        }
        out.sort_unstable_by_key(|(i, ..)| *i);
        Some(out)
    }
}

/// How far a point is above a plane, with none for what is as good as on it.
fn height(flat: &Flat, v: u32, pool: &Pool) -> f64 {
    let d = flat.dist(pool.points[v as usize]);
    if d.abs() <= WELD { 0.0 } else { d }
}

/// The pairs of facets whose boxes touch, both by where they begin along x.
fn pairs(a: &[Work], b: &[Work]) -> Vec<(u32, u32)> {
    let order = |list: &[Work]| {
        let mut ids: Vec<u32> = (0..list.len() as u32).collect();
        ids.sort_by(|&i, &j| list[i as usize].bounds.min.x.total_cmp(&list[j as usize].bounds.min.x));
        ids
    };
    let (ia, ib) = (order(a), order(b));
    let boxes: Vec<Bounds> = ib.iter().map(|&j| b[j as usize].bounds).collect();
    let tree = Tree::new(&boxes);
    let mut out = Vec::new();
    let mut found = Vec::new();
    for &i in &ia {
        let touches = |other: &Bounds| a[i as usize].bounds.touches(other, WELD);
        tree.visit(touches, |k| {
            if touches(&boxes[k as usize]) {
                found.push(k);
            }
        });
        found.sort_unstable();
        out.extend(found.drain(..).map(|k| (i, ib[k as usize])));
    }
    out
}

/// Records where two facets cross, on both.
fn meet(a: &mut Work, b: &mut Work, ia: u32, ib: u32, pool: &mut Pool) {
    let level = |work: &Work, flat: &Flat| work.loops.iter().flatten().all(|&v| height(flat, v, pool) == 0.0);
    if a.flat.n.dot(b.flat.n).abs() > 0.9 && (level(a, &b.flat) || level(b, &a.flat)) {
        let same = a.flat.n.dot(b.flat.n) > 0.0;
        a.level.push((ib, same));
        b.level.push((ia, same));
        a.segments.extend(edges_of(&b.loops));
        b.segments.extend(edges_of(&a.loops));
        return;
    }
    let Some(in_a) = a.reach(&b.flat, pool) else { return };
    let Some(in_b) = b.reach(&a.flat, pool) else { return };
    let along = a.flat.n.cross(b.flat.n);
    if along.len() < 1e-9 {
        return;
    }
    let along = along.unit();
    let mut hits: Vec<(f64, u32)> = Vec::new();
    for (work, reached) in [(&*a, in_a), (&*b, in_b)] {
        for (i, from, to) in reached {
            let (p, q) = work.sides[i as usize].ends;
            if from == 0.0 {
                hits.push((0.0, p));
            } else {
                // From the lower point number, so both facets of an edge get one answer.
                let ((u, du), (v, dv)) = if p < q { ((p, from), (q, to)) } else { ((q, to), (p, from)) };
                let p = pool.points[u as usize].lerp(pool.points[v as usize], du / (du - dv));
                hits.push((0.0, pool.add(p)));
            }
        }
    }
    for hit in &mut hits {
        hit.0 = along.dot(pool.points[hit.1 as usize]);
    }
    hits.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
    hits.dedup_by_key(|h| h.1);
    // Most stretches miss the smaller of the two, which is quicker to ask.
    let (small, large) = if a.sides.len() < b.sides.len() { (&*a, &*b) } else { (&*b, &*a) };
    let mut both = Vec::new();
    for w in hits.windows(2) {
        if w[1].0 - w[0].0 <= WELD * 0.5 {
            continue;
        }
        let mid = pool.points[w[0].1 as usize].lerp(pool.points[w[1].1 as usize], 0.5);
        if small.covers(mid) && large.covers(mid) {
            both.push((w[0].1, w[1].1));
        }
    }
    a.segments.extend_from_slice(&both);
    b.segments.append(&mut both);
}

/// A piece of a facet.
struct Piece {
    work: u32,
    region: Region,
}

impl Piece {
    fn facet(&self, works: &[Work], faces: u32, turned: bool) -> Facet {
        let work = &works[self.work as usize];
        let mut loops: Vec<Vec<u32>> = self.region.loops().cloned().collect();
        let mut flat = work.flat;
        if turned {
            loops.iter_mut().for_each(|l| l.reverse());
            flat = flat.flipped();
        }
        Facet { flat, loops, face: work.face + faces, at: work.at }
    }

    fn shape(&self, works: &[Work], pool: &Pool) -> Vec<Vec<V2>> {
        let axes = works[self.work as usize].axes;
        self.region.loops().map(|l| l.iter().map(|&v| flatten(axes, pool.points[v as usize])).collect()).collect()
    }

    fn area(&self, works: &[Work], pool: &Pool) -> f64 {
        self.shape(works, pool).iter().map(|l| arrange::signed_area(l.iter().copied())).sum()
    }

    /// A point well inside it.
    fn middle(&self, works: &[Work], pool: &Pool) -> Option<V3> {
        let work = &works[self.work as usize];
        arrange::interior_point(&self.shape(works, pool)).map(|p| work.flat.point(work.axes, p))
    }
}

/// Cuts each facet along its segments, and notes every edge the cuts made. A `tangled` facet may
/// have edges that cross one another, too.
fn split(works: &[Work], pool: &mut Pool, cuts: &mut FxMap<(u32, u32), ()>, tangled: bool) -> Vec<Piece> {
    let mut out = Vec::with_capacity(works.len());
    for (w, work) in works.iter().enumerate() {
        if work.segments.is_empty() && !(tangled && (work.loops.len() > 1 || work.loops[0].len() > 3)) {
            let mut loops = work.loops.iter().cloned();
            let outer = loops.next().unwrap_or_default();
            out.push(Piece { work: w as u32, region: Region { outer, holes: loops.collect() } });
            continue;
        }
        let mut net = Net::new(work);
        for (a, b) in edges_of(&work.loops) {
            net.add(a, b, false, pool);
        }
        for &(a, b) in &work.segments {
            net.add(a, b, true, pool);
        }
        net.cross(pool, tangled);
        let (segments, cut) = net.finish();
        for (&(a, b), &cut) in segments.iter().zip(&cut) {
            if cut {
                cuts.insert(edge_key(net.global[a as usize], net.global[b as usize]), ());
            }
        }
        for mut region in arrange::regions(&net.local, &segments) {
            let shape: Vec<Vec<V2>> =
                region.loops().map(|l| l.iter().map(|&v| net.local[v as usize]).collect()).collect();
            let Some(p) = arrange::interior_point(&shape) else { continue };
            if !work.inside(p) {
                continue;
            }
            for v in region.outer.iter_mut().chain(region.holes.iter_mut().flatten()) {
                *v = net.global[*v as usize];
            }
            out.push(Piece { work: w as u32, region });
        }
    }
    out
}

/// The segments in one facet's plane, cut where they cross.
struct Net {
    axes: (V3, V3),
    flat: Flat,
    ids: FxMap<u32, u32>,
    global: Vec<u32>,
    local: Vec<V2>,
    segments: Vec<(u32, u32, bool)>,
}

impl Net {
    fn new(work: &Work) -> Net {
        Net {
            axes: work.axes,
            flat: work.flat,
            ids: FxMap::default(),
            global: Vec::new(),
            local: Vec::new(),
            segments: Vec::new(),
        }
    }

    fn id(&mut self, v: u32, pool: &Pool) -> u32 {
        if let Some(&id) = self.ids.get(&v) {
            return id;
        }
        let id = self.global.len() as u32;
        self.ids.insert(v, id);
        self.global.push(v);
        self.local.push(flatten(self.axes, pool.points[v as usize]));
        id
    }

    fn add(&mut self, a: u32, b: u32, cut: bool, pool: &Pool) {
        if a != b {
            let (a, b) = (self.id(a, pool), self.id(b, pool));
            self.segments.push((a, b, cut));
        }
    }

    /// Finds where segments cross or touch, and splits them there. The facet's own edges fit
    /// already, unless it is `tangled`.
    fn cross(&mut self, pool: &mut Pool, tangled: bool) {
        let span = |s: &(u32, u32, bool), local: &[V2]| {
            let (a, b) = (local[s.0 as usize], local[s.1 as usize]);
            (v2(a.x.min(b.x), a.y.min(b.y)), v2(a.x.max(b.x), a.y.max(b.y)))
        };
        self.segments.sort_by(|p, q| span(p, &self.local).0.x.total_cmp(&span(q, &self.local).0.x));
        let boxes: Vec<(V2, V2)> = self.segments.iter().map(|s| span(s, &self.local)).collect();
        let mut stops: Vec<Vec<u32>> = vec![Vec::new(); self.segments.len()];
        for i in 0..self.segments.len() {
            for j in i + 1..self.segments.len() {
                if boxes[j].0.x > boxes[i].1.x + WELD {
                    break;
                }
                if boxes[j].0.y > boxes[i].1.y + WELD || boxes[i].0.y > boxes[j].1.y + WELD {
                    continue;
                }
                let ((a, b, cut_i), (c, d, cut_j)) = (self.segments[i], self.segments[j]);
                if !cut_i && !cut_j && !tangled {
                    continue;
                }
                let at = |v: u32| self.local[v as usize];
                let mut touched = false;
                for (s, p, q, ends) in [(i, a, b, [c, d]), (j, c, d, [a, b])] {
                    for v in ends {
                        if v == p || v == q {
                            touched = true;
                        } else if arrange::segment_distance(at(v), at(p), at(q)) <= WELD {
                            stops[s].push(v);
                            touched = true;
                        }
                    }
                }
                if touched {
                    continue;
                }
                let (e, f) = (at(b) - at(a), at(d) - at(c));
                let det = e.cross(f);
                if det == 0.0 {
                    continue;
                }
                let t = (at(c) - at(a)).cross(f) / det;
                let u = (at(c) - at(a)).cross(e) / det;
                if t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0 {
                    let p = self.flat.point(self.axes, at(a) + e * t);
                    let v = pool.add(p);
                    let v = self.id(v, pool);
                    stops[i].push(v);
                    stops[j].push(v);
                }
            }
        }
        let mut out = Vec::with_capacity(self.segments.len() * 2);
        for (&(a, b, cut), mut stops) in self.segments.iter().zip(stops) {
            let from = self.local[a as usize];
            stops.sort_by(|&p, &q| self.local[p as usize].dist(from).total_cmp(&self.local[q as usize].dist(from)));
            let mut last = a;
            for v in stops.into_iter().chain([b]) {
                if v != last {
                    out.push((last, v, cut));
                    last = v;
                }
            }
        }
        self.segments = out;
    }

    /// Each segment once, with whether a cut runs along it.
    fn finish(&self) -> (Vec<(u32, u32)>, Vec<bool>) {
        let mut keyed: Vec<((u32, u32), bool)> =
            self.segments.iter().map(|&(a, b, cut)| (edge_key(a, b), cut)).collect();
        keyed.sort_unstable_by_key(|(key, cut)| (*key, !*cut));
        keyed.dedup_by_key(|(key, _)| *key);
        keyed.into_iter().unzip()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Inside,
    Outside,
    /// On the other solid's boundary, facing the same way as it or the opposite way.
    Same,
    Opposite,
}

/// Pieces that meet across an edge no cut runs along: they are on the same side of everything.
fn patches(pieces: &[Piece], cuts: &FxMap<(u32, u32), ()>) -> Sets {
    let mut sets = Sets::new(pieces.len());
    let mut first: FxMap<(u32, u32), u32> = FxMap::default();
    for (i, piece) in pieces.iter().enumerate() {
        for points in piece.region.loops() {
            for k in 0..points.len() {
                let key = edge_key(points[k], points[(k + 1) % points.len()]);
                if cuts.contains_key(&key) {
                    continue;
                }
                match first.get(&key) {
                    Some(&j) => sets.join(i as u32, j),
                    None => {
                        first.insert(key, i as u32);
                    }
                }
            }
        }
    }
    sets
}

fn classify(
    pieces: &[Piece],
    works: &[Work],
    others: &[Work],
    cuts: &FxMap<(u32, u32), ()>,
    other: &Solid,
    pool: &Pool,
) -> Vec<Kind> {
    let mut sets = patches(pieces, cuts);
    let mut out = vec![Kind::Outside; pieces.len()];
    // The largest piece of each patch speaks for it.
    let mut speaker: FxMap<u32, (f64, u32)> = FxMap::default();
    let mut settled = vec![false; pieces.len()];
    for (i, piece) in pieces.iter().enumerate() {
        let work = &works[piece.work as usize];
        if !work.level.is_empty()
            && let Some(p) = piece.middle(works, pool)
        {
            let on = work.level.iter().find(|(j, _)| {
                let o = &others[*j as usize];
                o.inside(flatten(o.axes, p))
            });
            if let Some((_, same)) = on {
                out[i] = if *same { Kind::Same } else { Kind::Opposite };
                settled[i] = true;
                continue;
            }
        }
        let area = piece.area(works, pool);
        let entry = speaker.entry(sets.find(i as u32)).or_insert((area, i as u32));
        if area > entry.0 {
            *entry = (area, i as u32);
        }
    }
    let verdicts: FxMap<u32, Kind> = speaker
        .into_iter()
        .map(|(root, (_, i))| {
            let within = pieces[i as usize].middle(works, pool).is_some_and(|p| other.contains(p));
            (root, if within { Kind::Inside } else { Kind::Outside })
        })
        .collect();
    for i in 0..pieces.len() {
        if !settled[i] {
            out[i] = verdicts[&sets.find(i as u32)];
        }
    }
    out
}

/// A surface body cut along the faces of a solid, for some of its parts to go.
pub struct Parted {
    points: Vec<V3>,
    /// Each with the part it is of.
    facets: Vec<(Facet, usize)>,
    /// Which side of the solid each part is on.
    inside: Vec<bool>,
    faces: Vec<Face>,
    /// What the body ended at before, where, and round which of its faces.
    beyond: Vec<Face>,
    rims: Vec<(Brink, u32)>,
    /// What cut it: the facets, and the number of their faces.
    walls: Vec<Work>,
    tool: Vec<Face>,
}

/// A straight piece of what a surface body ends at.
#[derive(Clone, Copy)]
pub(crate) struct Brink {
    pub from: V3,
    pub to: V3,
    /// Which of those that it can end at.
    pub beyond: u32,
}

impl Brink {
    pub(crate) fn has(&self, p: V3) -> bool {
        let d = self.to - self.from;
        let t = ((p - self.from).dot(d) / d.dot(d).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
        p.dist(self.from + d * t) < 4.0 * WELD
    }
}

impl Parted {
    /// Cuts the faces of `a` along those of the closed `b`. What is on one side of it and hangs together is a part.
    pub fn new(a: &Solid, b: &Solid) -> Result<Parted> {
        if has_free_form(a) || has_free_form(b) {
            return Err(KernelError::Unsupported("Cutting a surface body along or through a free-form face".into()));
        }
        let own = Brep::of(a);
        let twin = |e: &Edge| {
            e.rim.is_none() && {
                let [one, two] = e.faces.map(|f| own.surface(f as usize));
                matches!(one, Surface::Cone { .. }) && !std::ptr::eq(one, two) && one.same(two).is_some()
            }
        };
        if own.edges.iter().any(twin) {
            return Err(KernelError::Unsupported(
                "Cutting a surface body with an edge between two faces of one cone".into(),
            ));
        }
        let mut pool = Pool::default();
        let (mut fa, mut fb) = (load(&mut pool, a), load(&mut pool, b));
        for (i, j) in pairs(&fa, &fb) {
            meet(&mut fa[i as usize], &mut fb[j as usize], i, j, &mut pool);
        }
        let mut cuts: FxMap<(u32, u32), ()> = FxMap::default();
        let pieces = split(&fa, &mut pool, &mut cuts, false);
        let kinds = classify(&pieces, &fa, &fb, &cuts, b, &pool);
        let level = |kind: &Kind| matches!(kind, Kind::Same | Kind::Opposite);
        // What lies in it altogether is not cut by it.
        if kinds.iter().any(level) && !kinds.iter().all(level) {
            return Err(KernelError::Unsupported("Cutting a surface body along a face that lies on it".into()));
        }
        let mut sets = Sets::new(pieces.len());
        let mut first: FxMap<(u32, u32), u32> = FxMap::default();
        for (i, piece) in pieces.iter().enumerate() {
            for (p, q) in piece.region.loops().flat_map(|l| edges_of(std::slice::from_ref(l))) {
                let other = *first.entry(edge_key(p, q)).or_insert(i as u32);
                if kinds[other as usize] == kinds[i] {
                    sets.join(other, i as u32);
                }
            }
        }
        let (mut numbers, mut inside) = (FxMap::default(), Vec::new());
        let mut facets = Vec::with_capacity(pieces.len());
        for (i, piece) in pieces.iter().enumerate() {
            let part = *numbers.entry(sets.find(i as u32)).or_insert_with(|| {
                inside.push(kinds[i] == Kind::Inside);
                inside.len() - 1
            });
            facets.push((piece.facet(&fa, 0, false), part));
        }
        let open = a.open.as_deref();
        let at = |v: u32| a.points[v as usize];
        let rims =
            a.facets.iter().flat_map(|f| edges_of(&f.loops).map(|side| (f.face, side))).filter_map(|(face, (p, q))| {
                let beyond = *open?.sides.get(&edge_key(p, q))?;
                Some((Brink { from: at(p), to: at(q), beyond }, face))
            });
        Ok(Parted {
            points: pool.points,
            facets,
            inside,
            faces: a.faces.clone(),
            beyond: open.map_or_else(Vec::new, |rims| rims.beyond.clone()),
            rims: rims.collect(),
            walls: fb,
            tool: b.faces.clone(),
        })
    }

    /// How many parts there are.
    pub fn count(&self) -> usize {
        self.inside.len()
    }

    /// Whether a part is inside the solid that it was cut with.
    pub fn inside(&self, part: usize) -> bool {
        self.inside[part]
    }

    /// These parts as one body, whole again where they meet. It ends at what cut it where the part beyond is gone.
    pub fn only(&self, has: impl Fn(usize) -> bool) -> Result<Solid> {
        let mut out = Solid { points: self.points.clone(), faces: self.faces.clone(), ..Solid::default() };
        out.facets.extend(self.facets.iter().filter(|(_, part)| has(*part)).map(|(facet, _)| facet.clone()));
        // What cut it is there twice: as it looks from inside, and from outside. On either side an edge runs along the
        // normal of the tool times that of the face.
        let (own, walls) = (self.beyond.len() as u32, self.tool.len() as u32);
        let mut beyond = self.beyond.clone();
        for flipped in [false, true] {
            let rank = if flipped { -1000 } else { 1000 };
            let made = |f: &Face| Face { rank, ..Face::new(f.surface.clone(), f.flip != flipped, f.label.clone()) };
            beyond.extend(self.tool.iter().map(made));
        }
        let mut brinks: FxMap<u32, Vec<Brink>> = FxMap::default();
        for (brink, face) in &self.rims {
            brinks.entry(*face).or_default().push(*brink);
        }
        ended(out, beyond, |p, q, facet| {
            let has = |brink: &&Brink| brink.has(p) && brink.has(q);
            if let Some(brink) = brinks.get(&facet.face).and_then(|own| own.iter().find(has)) {
                return Some(brink.beyond);
            }
            let middle = p.lerp(q, 0.5);
            let near = Bounds::of([middle].into_iter());
            let on = |w: &&Work| {
                w.bounds.touches(&near, 4.0 * WELD) && w.flat.dist(middle).abs() < 4.0 * WELD && w.covers(middle)
            };
            let wall = self.walls.iter().find(on)?;
            let within = facet.flat.n.cross(q - p).dot(wall.flat.n) < 0.0;
            Some(own + wall.face + if within { 0 } else { walls })
        })
    }
}

/// A body of these facets that ends at what `at` says, wherever one of them has a side for itself. That gets the ends
/// of the side and the facet, and gives the number of one of `beyond`.
pub(crate) fn ended(mut solid: Solid, beyond: Vec<Face>, at: impl Fn(V3, V3, &Facet) -> Option<u32>) -> Result<Solid> {
    mend(&mut solid);
    let mut count: FxMap<(u32, u32), u32> = FxMap::default();
    for (a, b) in solid.facets.iter().flat_map(|f| edges_of(&f.loops)) {
        *count.entry(edge_key(a, b)).or_default() += 1;
    }
    let mut rims = Rims { beyond, ..Rims::default() };
    for facet in &solid.facets {
        for (a, b) in edges_of(&facet.loops).filter(|(a, b)| count[&edge_key(*a, *b)] == 1) {
            // Without one, the check says so.
            if let Some(beyond) = at(solid.points[a as usize], solid.points[b as usize], facet) {
                rims.sides.insert(edge_key(a, b), beyond);
            }
        }
    }
    solid.open = Some(Box::new(rims));
    let solid = solid.dissolve();
    solid.check()?;
    Ok(solid)
}

/// Whether a solid goes from one side of the other to the other side at a cut, and still counts as on one
/// side there. Then the cuts do not go all the way round, and whole faces can be on the wrong side.
fn goes_through(both: [(&[Piece], &[Work], &[Kind]); 2], cuts: &FxMap<(u32, u32), ()>, pool: &Pool) -> bool {
    // For each solid what is beside a cut: which way its facet looks, which way it goes on, and its side.
    let beside = both.map(|(pieces, works, kinds)| {
        let mut out = FxMap::default();
        for (piece, kind) in pieces.iter().zip(kinds) {
            let n = works[piece.work as usize].flat.n;
            for l in piece.region.loops() {
                for (i, &p) in l.iter().enumerate() {
                    let q = l[(i + 1) % l.len()];
                    let along = pool.points[q as usize] - pool.points[p as usize];
                    if cuts.contains_key(&edge_key(p, q)) && along.len() > 1e-4 {
                        out.entry(edge_key(p, q)).or_insert_with(Vec::new).push((n, n.cross(along.unit()), *kind));
                    }
                }
            }
        }
        out
    });
    [(0, 1), (1, 0)].into_iter().any(|(own, other)| {
        beside[own].iter().any(|(key, list)| {
            let [(_, on, kind), (_, back, same)] = list[..] else { return false };
            let Some(walls) = beside[other].get(key) else { return false };
            let through = |n: &V3| on.dot(*n).min(back.dot(*n)) < -1e-3 && on.dot(*n).max(back.dot(*n)) > 1e-3;
            kind == same && matches!(kind, Kind::Inside | Kind::Outside) && walls.iter().all(|(n, ..)| through(n))
        })
    })
}

/// Splits edges at points that lie on them, where one side of an edge was cut and the other was
/// not: two answers a rounding error apart.
fn mend(solid: &mut Solid) {
    for _ in 0..3 {
        let mut sides: FxMap<(u32, u32), i32> = FxMap::default();
        for facet in &solid.facets {
            for (a, b) in edges_of(&facet.loops) {
                *sides.entry(edge_key(a, b)).or_default() += if a < b { 1 } else { -1 };
            }
        }
        let open: Vec<(u32, u32)> = sides.iter().filter(|(_, n)| **n != 0).map(|(k, _)| *k).collect();
        if open.is_empty() {
            return;
        }
        let mut ends: Vec<u32> = open.iter().flat_map(|&(a, b)| [a, b]).collect();
        ends.sort_unstable();
        ends.dedup();
        let mut stops: FxMap<(u32, u32), Vec<u32>> = FxMap::default();
        for &(a, b) in &open {
            let (pa, pb) = (solid.points[a as usize], solid.points[b as usize]);
            let d = pb - pa;
            let len = d.len();
            let mut on: Vec<(f64, u32)> = ends
                .iter()
                .filter(|&&v| v != a && v != b)
                .filter_map(|&v| {
                    let off = solid.points[v as usize] - pa;
                    let t = off.dot(d) / (len * len);
                    (t > 0.0 && t < 1.0 && (off - d * t).len() < 4.0 * WELD).then_some((t, v))
                })
                .collect();
            if !on.is_empty() {
                on.sort_by(|p, q| p.0.total_cmp(&q.0));
                stops.insert((a, b), on.into_iter().map(|(_, v)| v).collect());
            }
        }
        if stops.is_empty() {
            return;
        }
        for points in solid.facets.iter_mut().flat_map(|f| &mut f.loops) {
            let mut out = Vec::with_capacity(points.len() + 2);
            for i in 0..points.len() {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                out.push(a);
                if let Some(list) = stops.get(&edge_key(a, b)) {
                    if a < b {
                        out.extend(list);
                    } else {
                        out.extend(list.iter().rev());
                    }
                }
            }
            *points = out;
        }
        // An edge that now runs out and straight back bounds nothing.
        for facet in &mut solid.facets {
            for points in &mut facet.loops {
                loop {
                    let n = points.len();
                    let spur = (0..n).find(|&i| n > 2 && points[i] == points[(i + 2) % n]);
                    let Some(i) = spur else { break };
                    let (j, k) = ((i + 1) % n, (i + 2) % n);
                    let (hi, lo) = (j.max(k), j.min(k));
                    points.remove(hi);
                    points.remove(lo);
                }
            }
            facet.loops.retain(|l| l.len() > 2);
        }
        solid.facets.retain(|f| !f.loops.is_empty());
    }
}

/// Where a face of each solid now continues the other on the same surface, makes them one face.
fn merge_faces(solid: &mut Solid, first_of_b: u32) {
    let mut side: FxMap<(u32, u32), u32> = FxMap::default();
    for facet in &solid.facets {
        for edge in edges_of(&facet.loops) {
            side.insert(edge, facet.face);
        }
    }
    let mut sets = Sets::new(solid.faces.len());
    let mut asked: FxMap<(u32, u32), ()> = FxMap::default();
    for (&(a, b), &f) in &side {
        let Some(&g) = side.get(&(b, a)) else { continue };
        if (f < first_of_b) == (g < first_of_b) || asked.insert(edge_key(f, g), ()).is_some() {
            continue;
        }
        let (p, q) = (&solid.faces[f as usize], &solid.faces[g as usize]);
        if let Some(agree) = p.surface.same(&q.surface)
            && agree == (p.flip == q.flip)
            && p.surface.stands_for(&q.surface)
        {
            sets.join(f, g);
        }
    }
    for facet in &mut solid.facets {
        let face = sets.find(facet.face);
        if let [Some(old), Some(new)] = [facet.face, face].map(|f| solid.faces[f as usize].surface.free())
            && old != new
        {
            // The same surface with other parameters.
            let foot = new.foot(old.at(facet.at.x, facet.at.y).p, None);
            facet.at = v2(foot.u, foot.v);
        }
        facet.face = face;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clearance::tests::cuboid;

    #[test]
    fn a_gap_in_a_cut_is_seen() {
        let (a, b) = (cuboid(V3::ZERO, v3(2.0, 2.0, 2.0)), cuboid(v3(1.0, 1.0, 1.0), v3(3.0, 3.0, 3.0)));
        let mut pool = Pool::default();
        let (mut fa, mut fb) = (load(&mut pool, &a), load(&mut pool, &b));
        for (i, j) in pairs(&fa, &fb) {
            meet(&mut fa[i as usize], &mut fb[j as usize], i, j, &mut pool);
        }
        let mut cuts = FxMap::default();
        let pieces = [split(&fa, &mut pool, &mut cuts, false), split(&fb, &mut pool, &mut cuts, false)];
        let through = |cuts: &FxMap<(u32, u32), ()>| {
            let kinds =
                [classify(&pieces[0], &fa, &fb, cuts, &b, &pool), classify(&pieces[1], &fb, &fa, cuts, &a, &pool)];
            goes_through([(&pieces[0], &fa, &kinds[0]), (&pieces[1], &fb, &kinds[1])], cuts, &pool)
        };
        assert!(!through(&cuts));
        let gone = *cuts.keys().next().unwrap();
        cuts.remove(&gone);
        assert!(through(&cuts));
    }
}
