//! Makes a solid from patches of surfaces that meet at their borders, and flat caps where they are
//! open: a loft, or a sweep along any path.

use std::f64::consts::TAU;
use std::sync::Arc;

use crate::arrange;
use crate::boolean::crosses_itself;
use crate::build::{Curve, Dial, Registry};
use crate::freeform::{FreeForm, SIDES, Side};
use crate::helical::Helical;
use crate::math::{Frame, V2, V3, WELD, v2};
use crate::solid::{Face, Facet, KernelError, Label, Pool, Result, Solid, bounded};
use crate::surface::{Flat, Surface, flatten};

/// One side of the solid. Which way its normal points means nothing.
#[derive(Clone, Debug)]
pub struct Patch {
    pub surface: Arc<FreeForm>,
    pub label: Label,
}

/// A flat end: all borders in its plane that no other patch has are round it.
#[derive(Clone, Debug)]
pub struct Cap {
    pub plane: Flat,
    pub label: Label,
    pub rank: i32,
    /// The way y points in the sketch it is from, see `Face::up`.
    pub up: V3,
}

impl Patch {
    pub fn moved(&self, by: &Frame) -> Patch {
        Patch { surface: Arc::new(self.surface.moved(by)), label: self.label.clone() }
    }
}

impl Cap {
    pub fn moved(&self, by: &Frame) -> Cap {
        let (n, on) = (by.dir(self.plane.n), by.point(self.plane.n * self.plane.d));
        // As for a face, see `Solid::moved`.
        let up = by.dir(self.up) * if by.is_mirrored() { -1.0 } else { 1.0 };
        Cap { plane: Flat { n, d: n.dot(on) }, label: self.label.clone(), rank: self.rank, up }
    }
}

/// Borders nearer than this are one. The control points another program gives are rounded.
const NEAR: f64 = 2e-6;

/// A border of a patch, and the one of another patch that is the same curve.
struct Rail {
    patch: usize,
    side: Side,
    /// The other one, and whether it runs the other way.
    twin: Option<(usize, Side, bool)>,
}

/// The points of the solid on a border, each with the parameter that runs along it, which rises.
type Stops = Vec<(f64, u32)>;

/// The points at an angle with their parameters, and which of them divide what is there.
type Divided = (Vec<(u32, V2)>, Vec<Option<u32>>);

/// The solid that patches and caps enclose. A patch that is a piece of a plane, a cylinder or a cone
/// becomes a face of that kind.
pub fn sew(registry: &mut Registry, patches: &[Patch], caps: &[Cap]) -> Result<Solid> {
    sew_halved(registry, patches, caps, &[])
}

/// The same, with points where the edge between two patches ends and another begins, see `Face::halves`.
pub(crate) fn sew_halved(registry: &mut Registry, patches: &[Patch], caps: &[Cap], halves: &[V3]) -> Result<Solid> {
    let plain: Vec<Option<Surface>> = patches.iter().map(|p| p.surface.plain()).collect();
    let turn = registry.step();
    let mut lines = Vec::with_capacity(patches.len());
    for (patch, plain) in patches.iter().zip(&plain) {
        lines.push(divisions(&patch.surface, plain.as_ref(), turn)?);
    }
    let mut rails = rails(patches)?;
    // A round one says where the points on its borders are.
    let cuts = cuts(registry, patches);
    for rail in &mut rails {
        if let Some((other, side, back)) =
            rail.twin.filter(|(other, ..)| cuts[rail.patch].is_none() && cuts[*other].is_some())
        {
            *rail = Rail { patch: other, side, twin: Some((rail.patch, rail.side, back)) };
        }
    }

    let mut pool = Pool::default();
    let mut stops: Vec<[Stops; 4]> = patches.iter().map(|_| Default::default()).collect();
    let mut halved: Vec<Vec<V3>> = vec![Vec::new(); patches.len()];
    for rail in &rails {
        let s = &patches[rail.patch].surface;
        let dir = 1 - rail.side.0;
        let mut at = match (&cuts[rail.patch], arc(s, rail.side)) {
            (Some(cuts), _) => stops_at(s, rail.side, cuts),
            (None, Some((frame, r, sweep))) => {
                // Where another solid has the same circle, both have the same points on it.
                let dials = [Dial::flat(&frame, v2(0.0, 0.0))];
                let points = registry.agreed(&dials, 0.0, sweep, &[0.0]).into_iter().map(|t| {
                    let p = frame.at(Curve::Arc { c: v2(0.0, 0.0), r, start: 0.0, sweep }.at(t));
                    s.find_on(rail.side, p).0
                });
                points.collect()
            }
            (None, None) => {
                let mine = &lines[rail.patch][dir];
                match rail.twin {
                    Some((other, side, _)) if lines[other][1 - side.0].len() > mine.len() => {
                        let o = &patches[other].surface;
                        let across = |t: &f64| s.find_on(rail.side, o.on_side(side, *t).p).0;
                        lines[other][1 - side.0].iter().map(across).collect()
                    }
                    _ => mine.clone(),
                }
            }
        };
        for &p in rail.twin.iter().flat_map(|_| halves) {
            let (t, foot) = s.find_on(rail.side, p);
            if foot.p.dist(p) < WELD {
                at.push(t);
                halved[rail.patch].push(p);
                rail.twin.iter().for_each(|(other, ..)| halved[*other].push(p));
            }
        }
        at.sort_by(f64::total_cmp);
        let (low, high) = s.range(dir);
        at.retain(|t| t - low > 1e-9 * (high - low) && high - t > 1e-9 * (high - low));
        let at: Vec<f64> = std::iter::once(low).chain(at).chain([high]).collect();
        let mut ids: Stops = at.iter().map(|&t| (t, pool.add(s.on_side(rail.side, t).p))).collect();
        // Points so near to each other that they are one.
        let (n, last) = (ids.len() - 1, ids[ids.len() - 1].1);
        let all: Vec<u32> = ids.iter().map(|(_, id)| *id).collect();
        let mut i = 0;
        ids.retain(|(_, id)| {
            i += 1;
            i == 1 || i == n + 1 || (*id != all[i - 2] && (i < n || *id != last))
        });
        if let Some((other, side, back)) = rail.twin {
            let o = &patches[other].surface;
            let (first, last) = o.range(1 - side.0);
            let n = ids.len();
            let mut its: Stops = ids
                .iter()
                .enumerate()
                .map(|(i, (_, id))| {
                    let t = if i == 0 || i == n - 1 {
                        if (i == 0) == back { last } else { first }
                    } else {
                        o.find_on(side, pool.points[*id as usize]).0
                    };
                    (t, *id)
                })
                .collect();
            if back {
                its.reverse();
            }
            stops[other][side.0 * 2 + usize::from(side.1)] = its;
        }
        stops[rail.patch][rail.side.0 * 2 + usize::from(rail.side.1)] = ids;
    }

    // Each patch as triangles, seen from where its normal points.
    let mut meshes: Vec<(Vec<Vec<u32>>, Vec<V2>)> = Vec::with_capacity(patches.len());
    for (i, patch) in patches.iter().enumerate() {
        let s = &patch.surface;
        for (k, side) in SIDES.into_iter().enumerate().filter(|(_, side)| s.is_pole(*side)) {
            let (low, high) = s.range(1 - side.0);
            let tip = pool.add(s.on_side(side, low).p);
            stops[i][k] = vec![(low, tip), (high, tip)];
        }
        meshes.push(match plain[i] {
            _ if cuts[i].is_some() => strips(s, &stops[i], &mut pool),
            Some(Surface::Plane { .. }) => (vec![outline(&stops[i])], vec![v2(0.0, 0.0)]),
            _ => mesh(s, &lines[i], &stops[i], &mut pool)?,
        });
    }

    let (meshes, middles): (Vec<_>, Vec<_>) = meshes.into_iter().unzip();
    let turned = turned(patches.len(), &rails, &stops, &meshes, caps, &pool, patches)?;
    let mut solid = Solid::default();
    for (i, (patch, facets)) in patches.iter().zip(meshes).enumerate() {
        let mut face = Face::new(
            plain[i].clone().unwrap_or_else(|| Surface::Free(patch.surface.clone())),
            turned[i],
            patch.label.clone(),
        );
        face.halves = std::mem::take(&mut halved[i]);
        if plain[i].is_some() {
            // Its normal need not go the way of the patch.
            let middle = |dir: usize| (patch.surface.range(dir).0 + patch.surface.range(dir).1) * 0.5;
            let (u, v) = (middle(0), middle(1));
            let agree = face.surface.normal(patch.surface.at(u, v).p).dot(patch.surface.normal_at(u, v)) > 0.0;
            face.flip = turned[i] == agree;
        }
        for (mut points, at) in facets.into_iter().zip(&middles[i]) {
            if turned[i] {
                points.reverse();
            }
            let first = solid.facets.len();
            crate::build::push_facet(&mut solid.facets, &pool, points, i as u32);
            if face.surface.free().is_some() {
                solid.facets[first..].iter_mut().for_each(|facet| facet.at = *at);
            }
        }
        solid.faces.push(face);
    }
    for cap in caps {
        let mut border: Vec<(u32, u32)> = Vec::new();
        for rail in rails.iter().filter(|r| r.twin.is_none() && on_cap(&patches[r.patch].surface, r.side, cap)) {
            let points = &stops[rail.patch][rail.side.0 * 2 + usize::from(rail.side.1)];
            // The patch goes round its border to the left, and the cap the other way.
            let along = forward(rail.side) == turned[rail.patch];
            border.extend(points.windows(2).map(|w| if along { (w[0].1, w[1].1) } else { (w[1].1, w[0].1) }));
        }
        let base = border.first().map_or(V3::ZERO, |(a, _)| pool.points[*a as usize]);
        let area = border.iter().fold(V3::ZERO, |sum, (a, b)| {
            sum + (pool.points[*a as usize] - base).cross(pool.points[*b as usize] - base)
        });
        if border.is_empty() || area.len() < WELD * WELD {
            return Err(KernelError::Impossible("A flat end of the solid has nothing round it.".into()));
        }
        let flat = if area.dot(cap.plane.n) < 0.0 { cap.plane.flipped() } else { cap.plane };
        let face = solid.faces.len() as u32;
        for region in bounded(&pool.points, &flat, &border) {
            let loops = std::iter::once(region.outer).chain(region.holes).collect();
            solid.facets.push(Facet::new(flat, loops, face));
        }
        let surface = Surface::Plane { o: flat.n * flat.d, n: flat.n };
        solid.faces.push(Face { rank: cap.rank, up: cap.up, ..Face::new(surface, false, cap.label.clone()) });
    }
    solid.points = pool.points;
    let solid = solid.dissolve();
    solid.check()?;
    if crosses_itself(&solid) {
        return Err(KernelError::Impossible("The sides of the solid run through each other.".into()));
    }
    Ok(solid)
}

/// The angles about its axis that each round patch is cut at, from 0 to a whole turn and beyond: those of all other
/// cylinders about that axis, so that the facets of the two lie on each other.
fn cuts(registry: &mut Registry, patches: &[Patch]) -> Vec<Option<Vec<f64>>> {
    let ends = |s: &FreeForm, round: &Helical| {
        let [(u0, u1), (v0, v1)] = [s.range(0), s.range(1)];
        [(u0, v0), (u1, v0), (u0, v1), (u1, v1)].map(|(u, v)| round.angle(u, v))
    };
    let mut out = Vec::with_capacity(patches.len());
    // Each has to know first where the others end.
    for last in [false, true] {
        for s in patches.iter().map(|p| &p.surface) {
            let Some((round, r)) = s.round() else {
                out.extend(last.then_some(None));
                continue;
            };
            let dials = [Dial::flat(&round.frame, v2(0.0, 0.0))];
            let mut cuts = registry.agreed(&dials, 0.0, TAU, &ends(s, round));
            cuts.iter_mut().for_each(|t| *t *= TAU);
            cuts.pop();
            // An even division goes when another angle is next to it, also if this one ends there.
            cuts.extend(ends(s, round).map(|a| a.rem_euclid(TAU)));
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|a, b| *a - *b < alike(r));
            if cuts.len() > 1 && cuts[0] + TAU - cuts[cuts.len() - 1] < alike(r) {
                cuts.pop();
            }
            out.extend(last.then_some(Some(cuts)));
        }
    }
    out
}

/// Angles nearer than this are one at a radius, as points there are.
fn alike(r: f64) -> f64 {
    (WELD / r).max(1e-7)
}

/// The parameters on a border of a round patch where it passes the angles it is cut at.
fn stops_at(s: &FreeForm, side: Side, cuts: &[f64]) -> Vec<f64> {
    let Some((round, r)) = s.round() else { return Vec::new() };
    let (low, high) = s.range(1 - side.0);
    let angle = |t: f64| if side.0 == 0 { round.angle(s.end(side), t) } else { round.angle(t, s.end(side)) };
    let (from, to) = (angle(low), angle(high));
    let (start, end) = (from.min(to) + alike(r), from.max(to) - alike(r));
    let mut out = Vec::new();
    for turn in (start / TAU).floor() as i64 - 1..=(end / TAU).floor() as i64 {
        for a in cuts.iter().map(|a| a + TAU * turn as f64).filter(|a| (start..=end).contains(a)) {
            out.push(if side.0 == 0 {
                low + (high - low) * (a - from) / (to - from)
            } else {
                let p = s.on_side(side, low).p;
                s.find_on(side, round.about(p, a - from)).0
            });
        }
    }
    out
}

/// A round patch as strips along its axis, each between two of the angles it is cut at, and a place in each.
fn strips(s: &FreeForm, stops: &[Stops; 4], pool: &mut Pool) -> (Vec<Vec<u32>>, Vec<V2>) {
    let Some((round, r)) = s.round() else { return Default::default() };
    let [left, right, low, high] = stops;
    let [(u0, u1), (v0, v1)] = [s.range(0), s.range(1)];
    let mut border: Vec<(f64, u32, V2)> = Vec::new();
    let mut add = |at: V2, id: u32| border.push((round.angle(at.x, at.y), id, at));
    low.iter().for_each(|(t, id)| add(v2(*t, v0), *id));
    right.iter().skip(1).for_each(|(t, id)| add(v2(u1, *t), *id));
    high.iter().rev().skip(1).for_each(|(t, id)| add(v2(*t, v1), *id));
    left.iter().rev().skip(1).for_each(|(t, id)| add(v2(u0, *t), *id));
    border.pop();
    let mut angles: Vec<f64> = border.iter().map(|(a, ..)| *a).collect();
    angles.sort_by(f64::total_cmp);
    angles.dedup_by(|a, b| *a - *b < alike(r));
    let (mut facets, mut places) = (Vec::new(), Vec::new());
    let mut add = |ring: &[(u32, V2)]| {
        let sum = ring.iter().fold(v2(0.0, 0.0), |sum, (_, at)| sum + *at);
        facets.push(ring.iter().map(|(id, _)| *id).collect());
        places.push(sum * (1.0 / ring.len() as f64));
    };
    // Along a strip of a surface that closes, its parameter goes round as often as the surface turns. Nothing can be
    // further from the middle of its facet than half way round, so those are divided.
    let n = if s.closed()[0] { ((v1 - v0) * round.turn.abs() / (TAU / 6.0)).ceil().max(1.0) as usize } else { 1 };
    let on =
        |angle: f64| border.iter().filter(move |(a, ..)| (a - angle).abs() < alike(r)).map(|(_, id, at)| (*id, *at));
    if n == 1 {
        for w in angles.windows(2) {
            let within = |a: &f64| (w[0] - alike(r)..w[1] + alike(r)).contains(a);
            add(&border.iter().filter(|(a, ..)| within(a)).map(|(_, id, at)| (*id, *at)).collect::<Vec<_>>());
        }
        return (facets, places);
    }
    // What is at each angle from low to high, and where in that it is divided.
    let mut lines: Vec<Divided> = Vec::with_capacity(angles.len());
    for a in &angles {
        let mut points: Vec<(u32, V2)> = on(*a).collect();
        points.sort_by(|(_, p), (_, q)| p.y.total_cmp(&q.y));
        let [(low, p), (high, q)] = [points[0], points[points.len() - 1]];
        let [low, high] = [low, high].map(|id| pool.points[id as usize]);
        let mut divided = vec![None; n + 1];
        for (i, divided) in divided.iter_mut().enumerate().take(n).skip(1) {
            let t = (v0 + (v1 - v0) * i as f64 / n as f64 - p.y) / (q.y - p.y);
            if (1e-3..1.0 - 1e-3).contains(&t) {
                let (place, guess) = (low.lerp(high, t), p + (q - p) * t);
                let foot = s.place_of(place, (guess.x, guess.y));
                let id = pool.add(place);
                points.push((id, v2(s.unwound(0, foot.u, guess.x), foot.v)));
                *divided = Some(id);
            }
        }
        points.sort_by(|(_, p), (_, q)| p.y.total_cmp(&q.y));
        lines.push((points, divided));
    }
    let ahead = round.angle(u1, v0) > round.angle(u0, v0);
    for w in lines.windows(2) {
        let (one, two) = if ahead { (&w[1], &w[0]) } else { (&w[0], &w[1]) };
        let mut from = [0, 0];
        for i in 1..=n {
            let places = [one, two].map(|(points, divided)| points.iter().position(|(id, _)| Some(*id) == divided[i]));
            let to = match places {
                [Some(a), Some(b)] => [a, b],
                _ if i == n => [one.0.len() - 1, two.0.len() - 1],
                _ => continue,
            };
            let ring: Vec<(u32, V2)> =
                one.0[from[0]..=to[0]].iter().chain(two.0[from[1]..=to[1]].iter().rev()).copied().collect();
            add(&ring);
            from = to;
        }
    }
    (facets, places)
}

/// Whether the inside of a patch is on the left of a border that is gone along with its parameter.
fn forward(side: Side) -> bool {
    side == (1, false) || side == (0, true)
}

fn on_cap(s: &FreeForm, side: Side, cap: &Cap) -> bool {
    let (low, high) = s.range(1 - side.0);
    (0..=16).all(|i| cap.plane.dist(s.on_side(side, low + (high - low) * f64::from(i) / 16.0).p).abs() < NEAR)
}

/// Every border once.
fn rails(patches: &[Patch]) -> Result<Vec<Rail>> {
    let mut rest: Vec<(usize, Side)> = Vec::new();
    for (i, patch) in patches.iter().enumerate() {
        rest.extend(SIDES.into_iter().filter(|side| !patch.surface.is_pole(*side)).map(|side| (i, side)));
    }
    let ends = |&(i, side): &(usize, Side)| {
        let s = &patches[i].surface;
        let (low, high) = s.range(1 - side.0);
        [low, (low + high) * 0.5, high].map(|t| s.on_side(side, t).p)
    };
    let known: Vec<[V3; 3]> = rest.iter().map(ends).collect();
    let mut used = vec![false; rest.len()];
    let mut out = Vec::new();
    for a in 0..rest.len() {
        if used[a] {
            continue;
        }
        let ((patch, side), [from, _, to]) = (rest[a], known[a]);
        let s = &patches[patch].surface;
        let mut twins = Vec::new();
        for b in a + 1..rest.len() {
            let [p, _, q] = known[b];
            let (along, back) = (from.dist(p) + to.dist(q) < 2.0 * NEAR, from.dist(q) + to.dist(p) < 2.0 * NEAR);
            if used[b] || !(along || back) {
                continue;
            }
            let (other, its) = rest[b];
            let o = &patches[other].surface;
            let (low, high) = s.range(1 - side.0);
            let mut seen = Vec::new();
            let same = (1..16).all(|i| {
                let p = s.on_side(side, low + (high - low) * f64::from(i) / 16.0).p;
                let (t, foot) = o.find_on(its, p);
                seen.push(t);
                foot.p.dist(p) < NEAR
            });
            if same {
                twins.push((b, other, its, if along && back { seen[0] > seen[14] } else { back }));
            }
        }
        if twins.len() > 1 {
            return Err(KernelError::Impossible("More than two sides of the solid meet at one edge.".into()));
        }
        used[a] = true;
        let twin = twins.pop().map(|(b, other, its, back)| {
            used[b] = true;
            (other, its, back)
        });
        out.push(Rail { patch, side, twin });
    }
    Ok(out)
}

/// The circle a border is an arc of: a frame at its centre with the start on the x axis, the radius
/// and how far it turns.
fn arc(s: &FreeForm, side: Side) -> Option<(Frame, f64, f64)> {
    const STEPS: usize = 48;
    let (low, high) = s.range(1 - side.0);
    let points: Vec<V3> =
        (0..=STEPS).map(|i| s.on_side(side, low + (high - low) * i as f64 / STEPS as f64).p).collect();
    let (p, q, r) = (points[0], points[STEPS / 3], points[2 * STEPS / 3]);
    let (u, v) = (q - p, r - p);
    let across = u.cross(v);
    if across.len() < 1e-9 * u.len().max(v.len()).max(1e-9) {
        return None;
    }
    let c = p + (across.cross(u) * v.dot(v) + v.cross(across) * u.dot(u)) * (0.5 / across.dot(across));
    let radius = c.dist(p);
    // A border that is almost straight is no arc of a circle that nothing else can share.
    if radius > 1e3 * s.size() {
        return None;
    }
    let frame = Frame::new(c, across, p - c);
    let on = |p: &V3| {
        let l = frame.local(*p);
        l.z.abs().max((l.x.hypot(l.y) - radius).abs()) < 1e-7 * radius.max(1.0)
    };
    if !points.iter().all(on) {
        return None;
    }
    let turn = |w: &[V3]| {
        let (a, b) = (frame.flat(w[0]), frame.flat(w[1]));
        a.cross(b).atan2(a.dot(b))
    };
    let sweep: f64 = points.windows(2).map(turn).sum();
    (sweep > 1e-6).then_some((frame, radius, sweep))
}

/// The parameters of the lines a patch is divided along, ends included, so that its facets turn as
/// little from one to the next as those of a round face, and stay as close to it.
fn divisions(s: &FreeForm, plain: Option<&Surface>, turn: f64) -> Result<[Vec<f64>; 2]> {
    const ALONG: usize = 12;
    let place = |(a, b): (f64, f64), k: usize, n: usize| a + (b - a) * k as f64 / n as f64;
    let folded = || KernelError::Impossible("A side of the solid folds over itself.".to_owned());
    let mut counts: [Vec<f64>; 2] = [0, 1].map(|dir| vec![1.0f64; s.spans(dir).len()]);
    for (dir, counts) in counts.iter_mut().enumerate() {
        let whole = s.range(1 - dir);
        for (i, span) in s.spans(dir).iter().enumerate() {
            for row in 0..=8 {
                let still = place(whole, row, 8);
                let (mut ways, mut normals) = (0.0, 0.0);
                let mut last: Option<(V3, V3)> = None;
                for k in 0..=ALONG {
                    let t = place(*span, k, ALONG);
                    let (u, v) = if dir == 0 { (t, still) } else { (still, t) };
                    let spot = s.at(u, v);
                    let (way, normal) = (if dir == 0 { spot.du } else { spot.dv }, s.normal_at(u, v));
                    if way.len() * (s.range(dir).1 - s.range(dir).0) < 1e-6 * s.size() {
                        continue;
                    }
                    let now = (way.unit(), normal);
                    if let Some((way, normal)) = last {
                        let angle = |a: V3, b: V3| a.cross(b).len().atan2(a.dot(b));
                        let step = angle(normal, now.1);
                        if step > 1.5 {
                            return Err(folded());
                        }
                        ways += angle(way, now.0);
                        normals += step;
                    }
                    last = Some(now);
                }
                counts[i] = counts[i].max((ways.max(normals) / turn - 1e-6).ceil());
            }
        }
        // A crease in the middle would have to be an edge, and so would one where it closes.
        let spans = s.spans(dir);
        let (first, last) = (spans[0], spans[spans.len() - 1]);
        let ends = s.closed()[dir].then_some((last, first));
        for (one, two) in spans.windows(2).map(|w| (w[0], w[1])).chain(ends) {
            for row in (0..=8).filter(|row| !(row % 8 == 0 && s.is_pole((1 - dir, *row == 8)))) {
                let still = place(whole, row, 8);
                let normal = |t: f64| if dir == 0 { s.normal_at(t, still) } else { s.normal_at(still, t) };
                let gap = 1e-7 * (whole.1 - whole.0).min(one.1 - one.0);
                if normal(one.1 - gap).dist(normal(two.0 + gap)) > 1e-3 {
                    return Err(KernelError::Unsupported("A side with a crease in it".into()));
                }
            }
        }
    }
    if plain.is_none() {
        // A round face of this size leaves so much between its facets and itself.
        let room = (1.0 - (turn * 0.5).cos()) * s.size() * 0.5;
        let (mut worst, mut both) = (0.0f64, [false; 2]);
        for (i, su) in s.spans(0).iter().enumerate() {
            for (j, sv) in s.spans(1).iter().enumerate() {
                let (hu, hv) = ((su.1 - su.0) / counts[0][i], (sv.1 - sv.0) / counts[1][j]);
                for k in 0..25 {
                    let (u, v) = (place(*su, k / 5, 4), place(*sv, k % 5, 4));
                    let [uu, uv, vv] = s.bends(u, v);
                    let parts = [uu * hu * hu / 8.0, uv * hu * hv / 4.0, vv * hv * hv / 8.0];
                    let off: f64 = parts.iter().sum();
                    if off > room {
                        both[0] |= parts[0] + parts[1] > 0.2 * off;
                        both[1] |= parts[2] + parts[1] > 0.2 * off;
                    }
                    worst = worst.max(off);
                }
            }
        }
        for dir in (0..2).filter(|dir| both[*dir]) {
            counts[dir].iter_mut().for_each(|n| *n = (*n * (worst / room).sqrt()).ceil());
        }
    }
    let total = |dir: usize| counts[dir].iter().sum::<f64>();
    if total(0) * total(1) > 250_000.0 {
        return Err(KernelError::Unsupported("A side this winding".into()));
    }
    Ok([0, 1].map(|dir| {
        let mut out = vec![s.range(dir).0];
        for (span, n) in s.spans(dir).iter().zip(&counts[dir]) {
            out.extend((1..=*n as usize).map(|k| place(*span, k, *n as usize)));
        }
        out
    }))
}

/// The points round a patch.
fn outline(stops: &[Stops; 4]) -> Vec<u32> {
    let [left, right, low, high] = stops;
    let mut out: Vec<u32> = Vec::new();
    out.extend(low.iter().map(|s| s.1));
    out.extend(right.iter().skip(1).map(|s| s.1));
    out.extend(high.iter().rev().skip(1).map(|s| s.1));
    out.extend(left.iter().rev().skip(1).map(|s| s.1));
    out
}

/// A patch as triangles: a grid with a strip round it to the points of the borders.
fn mesh(s: &FreeForm, lines: &[Vec<f64>; 2], stops: &[Stops; 4], pool: &mut Pool) -> Result<(Vec<Vec<u32>>, Vec<V2>)> {
    let [left, right, low, high] = stops;
    let mut out = Triangles::default();
    let mut inner = [0, 1].map(|dir| lines[dir][1..lines[dir].len() - 1].to_vec());
    let bare = |a: &Stops, b: &Stops| a.len() == 2 && b.len() == 2;
    let [(u0, u1), (v0, v1)] = [s.range(0), s.range(1)];
    if inner[1].is_empty() && bare(left, right) {
        out.strip(low, high, |u, two| v2(u, if two { v1 } else { v0 }));
        return Ok((out.points, out.middles));
    }
    if inner[0].is_empty() && bare(low, high) {
        out.strip(right, left, |v, two| v2(if two { u0 } else { u1 }, v));
        return Ok((out.points, out.middles));
    }
    for (dir, inner) in inner.iter_mut().enumerate() {
        if inner.is_empty() {
            inner.push((s.range(dir).0 + s.range(dir).1) * 0.5);
        }
    }
    let [us, vs] = inner;
    let ids: Vec<Vec<u32>> =
        us.iter().map(|&u| vs.iter().map(|&v| pool.add(s.at(u, v).p)).collect::<Vec<_>>()).collect();
    for i in 0..us.len() - 1 {
        for j in 0..vs.len() - 1 {
            let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            let [a, b, c, d] = corners.map(|(i, j)| ids[i][j]);
            let middle = s.at((us[i] + us[i + 1]) * 0.5, (vs[j] + vs[j + 1]) * 0.5).p;
            let off = |p: u32, q: u32| pool.points[p as usize].lerp(pool.points[q as usize], 0.5).dist(middle);
            let halves = if off(a, c) <= off(b, d) { [[0, 1, 2], [0, 2, 3]] } else { [[0, 1, 3], [1, 2, 3]] };
            for half in halves {
                let at = half.map(|k| v2(us[corners[k].0], vs[corners[k].1]));
                out.add(half.map(|k| [a, b, c, d][k]), at);
            }
        }
    }
    let row = |j: usize| us.iter().enumerate().map(|(i, u)| (*u, ids[i][j])).collect::<Stops>();
    let column = |i: usize| vs.iter().enumerate().map(|(j, v)| (*v, ids[i][j])).collect::<Stops>();
    let (first, last) = ((us[0], vs[0]), (us[us.len() - 1], vs[vs.len() - 1]));
    out.strip(low, &row(0), |u, two| v2(u, if two { first.1 } else { v0 }));
    out.strip(&row(vs.len() - 1), high, |u, two| v2(u, if two { v1 } else { last.1 }));
    out.strip(&column(0), left, |v, two| v2(if two { u0 } else { first.0 }, v));
    out.strip(right, &column(us.len() - 1), |v, two| v2(if two { last.0 } else { u1 }, v));
    Ok((out.points, out.middles))
}

/// Triangles on a patch, each with the parameters of its middle. To look for that from the middle in space
/// can find the other side of a thin patch.
#[derive(Default)]
struct Triangles {
    points: Vec<Vec<u32>>,
    middles: Vec<V2>,
}

impl Triangles {
    fn add(&mut self, points: [u32; 3], at: [V2; 3]) {
        if points[0] != points[1] && points[1] != points[2] && points[2] != points[0] {
            self.points.push(points.to_vec());
            self.middles.push((at[0] + at[1] + at[2]) * (1.0 / 3.0));
        }
    }

    /// The triangles between two rows of points, the second on the left of the first. `place` has the parameters
    /// of a point of the first row or the second.
    fn strip(&mut self, one: &Stops, two: &Stops, place: impl Fn(f64, bool) -> V2) {
        // A border that is a point is there at every parameter: across from the side of the other row.
        let tip = |row: &Stops| row.iter().all(|stop| stop.1 == row[0].1);
        let (sharp, blunt) = (tip(one), tip(two));
        let (mut i, mut j) = (0, 0);
        while i + 1 < one.len() || j + 1 < two.len() {
            let first =
                j + 1 == two.len() || i + 1 < one.len() && one[i].0 + one[i + 1].0 <= two[j].0 + two[j + 1].0 + 1e-12;
            if first {
                i += 1;
                let (from, to) = (one[i - 1], one[i]);
                let across = if blunt { (from.0 + to.0) * 0.5 } else { two[j].0 };
                self.add([from.1, to.1, two[j].1], [place(from.0, false), place(to.0, false), place(across, true)]);
            } else {
                j += 1;
                let (from, to) = (two[j - 1], two[j]);
                let across = if sharp { (from.0 + to.0) * 0.5 } else { one[i].0 };
                self.add([one[i].1, to.1, from.1], [place(across, false), place(to.0, true), place(from.0, true)]);
            }
        }
    }
}

/// Which patches have to be turned round, so that all look out of the solid.
fn turned(
    count: usize,
    rails: &[Rail],
    stops: &[[Stops; 4]],
    meshes: &[Vec<Vec<u32>>],
    caps: &[Cap],
    pool: &Pool,
    patches: &[Patch],
) -> Result<Vec<bool>> {
    let torn = || KernelError::Impossible("The sides of the solid do not close.".to_owned());
    // Two that share a border go along it in opposite directions.
    let mut next: Vec<Vec<(usize, bool)>> = vec![Vec::new(); count];
    for rail in rails {
        if let Some((other, side, back)) = rail.twin {
            let same = (forward(rail.side) == forward(side)) != back;
            if rail.patch == other {
                if same {
                    return Err(KernelError::Impossible("A side of the solid has only one side.".into()));
                }
                continue;
            }
            next[rail.patch].push((other, same));
            next[other].push((rail.patch, same));
        }
    }
    let mut out = vec![false; count];
    let mut part = vec![usize::MAX; count];
    let mut parts = 0;
    for start in 0..count {
        if part[start] != usize::MAX {
            continue;
        }
        part[start] = parts;
        let mut todo = vec![start];
        while let Some(i) = todo.pop() {
            for &(j, flip) in &next[i] {
                if part[j] == usize::MAX {
                    (part[j], out[j]) = (parts, out[i] != flip);
                    todo.push(j);
                } else if out[j] != (out[i] != flip) {
                    return Err(KernelError::Impossible("The solid has no inside.".into()));
                }
            }
        }
        parts += 1;
    }
    // Each part by itself with its flat ends has a volume above zero.
    let mut volume = vec![0.0; parts];
    let at = |v: u32| pool.points[v as usize];
    let base = pool.points.first().copied().unwrap_or(V3::ZERO);
    for (i, facets) in meshes.iter().enumerate() {
        let sign = if out[i] { -1.0 } else { 1.0 };
        for points in facets {
            let a = at(points[0]) - base;
            for w in points[1..].windows(2) {
                volume[part[i]] += sign * a.dot((at(w[0]) - base).cross(at(w[1]) - base));
            }
        }
    }
    // The border of a part on each cap, as lines.
    let mut rims: Vec<(usize, usize, Vec<[V3; 2]>)> = Vec::new();
    for rail in rails.iter().filter(|r| r.twin.is_none()) {
        let cap = caps.iter().position(|cap| on_cap(&patches[rail.patch].surface, rail.side, cap)).ok_or_else(torn)?;
        let points = &stops[rail.patch][rail.side.0 * 2 + usize::from(rail.side.1)];
        let along = forward(rail.side) == out[rail.patch];
        let middle = caps[cap].plane.n * caps[cap].plane.d - base;
        let own = part[rail.patch];
        let k = match rims.iter().position(|(p, c, _)| *p == own && *c == cap) {
            Some(k) => k,
            None => {
                rims.push((own, cap, Vec::new()));
                rims.len() - 1
            }
        };
        for w in points.windows(2) {
            let (a, b) = (at(w[0].1), at(w[1].1));
            let (a, b) = if along { (a, b) } else { (b, a) };
            volume[own] += middle.dot((a - base).cross(b - base));
            rims[k].2.push([a, b]);
        }
    }
    let mut hole = vec![false; parts];
    for (own, cap, lines) in &rims {
        let plane = &caps[*cap].plane;
        let axes = plane.axes();
        let p = flatten(axes, lines[0][0]);
        for (_, _, others) in rims.iter().filter(|(p, c, _)| p != own && c == cap) {
            let odd = others.iter().filter(|l| arrange::right_of(p, flatten(axes, l[0]), flatten(axes, l[1]))).count();
            if odd % 2 == 1 && *cap == rims.iter().find(|r| r.0 == *own).map_or(*cap, |r| r.1) {
                hole[*own] = !hole[*own];
            }
        }
    }
    for i in 0..count {
        out[i] ^= (volume[part[i]] < 0.0) != hole[part[i]];
    }
    Ok(out)
}
