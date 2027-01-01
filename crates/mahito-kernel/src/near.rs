//! Where two solids are closer to one another than facets are to their faces.
//!
//! There the facets can cross where the faces only come close, or miss each other where the faces do
//! cross. What came of a boolean tells of both: its corners are on their faces, each edge of one solid
//! that goes through a face of the other has a corner there, and where two faces cross there is an edge.
//! If not, smaller facets can put it right, until they would be too small to tell apart.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::f64::consts::PI;

use crate::arrange::{inside, near_boundary};
use crate::brep::{
    flaws, flaws_left, is_on, nodes_between, settled, settled_near, settled_points, sides_of_edges, strays,
    turned_area, turned_back,
};
use crate::math::{V3, WELD, off_segment};
use crate::solid::{Bounds, Facet, FxMap, Sets, Solid, edge_key, edges_of};
use crate::surface::{Surface, flatten, settle};
use crate::tree::Boxes;

/// Facets with more than this between their normals are not of faces that nearly touch: each turns by at
/// most 0.09 from the middle of a facet to its end, with 36 facets a turn.
const STEEP: f64 = 0.3;

/// What crosses at less than this is along the other for all that rounding tells.
const GRAZE: f64 = 1e-6;

/// Normals of facets have less than this from rounding, where points that were cut are close together.
const VAGUE: f64 = 1e-3;

/// Faces that go on in one another, as at a fillet, have less than this between them. Rounding gives more
/// than nothing.
const SMOOTH: f64 = 1e-2;

/// How near to all its surfaces a point has to come to be where they cross. Where they only come close,
/// the last step ends further away.
const SETTLED: f64 = 1e-10;

/// How far from its place a corner can be along a face that is straight across: it can have become one with
/// another, and that with a third.
const PLACE: f64 = 4.0 * WELD;

/// A circle at less than this below the tip of a cone can be too small for the points of a facet each.
const FINE: f64 = 1e3 * WELD;

/// Faces that go on in one another are one where they are nearer than this. In a real frame, the fillet along an
/// arc went 0.05 µm into the arc after it.
const CLOSE: f64 = 8e-6;

/// How far a circle goes out from a chord, over how long that is, if it has 12 of them.
const ROUGH: f64 = 0.066;

/// An arc is furthest from a chord half way, but another curve can be a little further beside that.
const BESIDE: f64 = 1.2;

/// Whether the facets of what two solids gave cross where the faces of the two do, as far as can be told from
/// them. `exact` has its points in their exact places.
pub(crate) fn crosses_as_faces([a, b]: [&Solid; 2], out: &Solid, exact: &[V3]) -> bool {
    let (one, two) = (a.bounds().with_faces(), b.bounds().with_faces());
    if !one.touches(&two, 0.0) {
        return true;
    }
    // The rest is as it was.
    let (mut near_a, mut near_b) = (Near::all(a, &two), Near::all(b, &one));
    let room = near_a.iter().chain(&near_b).map(|n| n.slack).fold(WELD, f64::max);
    let (one, two) = (a.bounds(), b.bounds());
    let within = Bounds { min: one.min.max(two.min), max: one.max.min(two.max) }.wider(room);
    [&mut near_a, &mut near_b].into_iter().for_each(|near| near.retain(|n| n.bounds.touches(&within, 0.0)));
    let mut changed: Vec<&Facet> = out.facets.iter().filter(|f| out.facet_bounds(f).touches(&within, 0.0)).collect();
    if strays(out, changed.iter().copied(), exact) >= WELD {
        return false;
    }
    // Facets of flat faces cross where those do.
    let round = near_a.iter().chain(&near_b).any(|n| n.slack > 0.0);
    if !round || near_a.is_empty() || near_b.is_empty() {
        return true;
    }
    let (one, two) = (Side::new(a, near_a), Side::new(b, near_b));
    let (mut rims, corners) = (Rims::of(out, exact, &changed), Corners::of(&changed, exact));
    let ends = |one, two| pierces(one, two, &corners, &rims) || pricks(one, two, &rims);
    let smooth = Cell::new(None);
    let goes_on = |s: &Surface, t: &Surface| {
        let pairs = smooth.take().unwrap_or_else(|| [a, b].map(smooth_edges).concat());
        let found = pairs
            .iter()
            .any(|[p, q]| p.same(s).is_some() && q.same(t).is_some() || p.same(t).is_some() && q.same(s).is_some());
        smooth.set(Some(pairs));
        found
    };
    // It can seem right and still have facets that are too large to measure what is there, or be along
    // another face where they cross the other way.
    if ends(&one, &two)
        || ends(&two, &one)
        || skips(&one, &two, &rims)
        || is_rough(&rims, [&one.rims, &two.rims])
        || rims.list.iter().any(flips)
        || goes_over(&rims, [&one.rims, &two.rims])
    {
        return false;
    }
    let sides = [&one, &two];
    let any_turns =
        |facets: &[&Facet]| turns(out, facets, exact) || !turned_back(out, facets.iter().copied(), exact).is_empty();
    let mut straight = !any_turns(&changed);
    if !straight {
        // What turns further from the other solid did so before.
        let by_both = |f: &&Facet| {
            let bounds = out.facet_bounds(f);
            sides.iter().all(|side| side.is_near(&bounds, room + FINE))
        };
        changed.retain(by_both);
        straight = !any_turns(&changed);
        rims = Rims::of(out, exact, &changed);
    }
    if straight {
        let of = |solid: &Solid| flaws(solid, &settled_points(solid), goes_on);
        // What one of the two had before is not of this.
        let is_flawed = || flaws(out, exact, goes_on).checked_sub(1).is_some_and(|found| found >= of(a) + of(b));
        return !(is_astray(sides, &within, out, &changed, exact, &rims)
            || can_be_frayed(out, &changed, &rims, exact) && is_flawed());
    }
    // What is made of it has the edges that turn closed up.
    let closed = settled(out);
    let changed: Vec<&Facet> = closed.facets.iter().filter(|f| closed.facet_bounds(f).touches(&within, 0.0)).collect();
    let rims = Rims::of(&closed, &closed.points, &changed);
    let of = |solid: &Solid, closed: &Solid| flaws_left(solid, closed, goes_on);
    let is_flawed = || {
        let found = of(out, &closed);
        found > 0 && found > of(a, &settled(a)) + of(b, &settled(b))
    };
    !(is_astray(sides, &within, &closed, &changed, &closed.points, &rims) || is_flawed())
}

/// Whether an edge between two solids goes on past one of their faces, a cone has its tip on the wrong side, or
/// a body has nothing in it.
fn is_astray(sides: [&Side; 2], within: &Bounds, out: &Solid, changed: &[&Facet], exact: &[V3], rims: &Rims) -> bool {
    let from = (!std::ptr::eq(exact, &out.points[..])).then_some(&out.points[..]);
    goes_past(sides, within, from, rims) || misses_tip(out, changed, exact) || has_husk(out, changed, exact)
}

/// Whether an edge of one solid goes through a face of the other where the result has no corner, or not the
/// two edges that begin there: each of its faces crosses that one.
fn pierces(one: &Side, two: &Side, corners: &Corners, rims: &Rims) -> bool {
    one.rims.list.iter().any(|rim| {
        two.near(&rim.bounds, WELD).into_iter().any(|near| {
            let [p, q] = rim.ends.map(|p| near.facet.flat.dist(p));
            let reach = rim.slack + near.slack;
            let on = [rim.faces[0].0, rim.faces[1].0, near.surface()];
            let in_face = || on[..2].iter().any(|s| s.same(on[2]).is_some());
            if reach == 0.0 || p.min(q) > reach || p.max(q) < -reach || in_face() {
                return false;
            }
            clipped(rim.ends, &near.bounds).into_iter().any(|start| {
                let p = settle(start, &on);
                let slope = on[2].normal(p).dot(rim.along(p)).abs();
                let next = |step: f64| {
                    let q = settle(p + rim.along(p) * step, &on[..2]);
                    (q, rim.along(q))
                };
                goes_in(on[2], (p, rim.along(p)), next, rim.ends[0].dist(rim.ends[1]))
                    && on.iter().all(|s| s.dist(p).abs() < SETTLED)
                    && rim.has(p)
                    // Where the edge ends on the face, they only touch.
                    && !rim.ends_at(p, PLACE / slope)
                    && !(corners.has(&on, p, rim.room(p, slope))
                        && (rim.is_smooth(p) || (0..2).all(|i| rims.begins(&on, i, p, rim.room(p, slope)))))
                    && crosses_in(rim, two, near.facet.face, p)
            })
        })
    })
}

/// Whether a line that goes through a surface at a point gets further in than points that are one, before it
/// comes out again. `next` has where it is a step on and its direction there, and `long` is how long it is.
fn goes_in(surface: &Surface, at: (V3, V3), next: impl Fn(f64) -> (V3, V3), long: f64) -> bool {
    // Short enough for the surface to bend evenly along it.
    let step = 0.01 * long;
    let slope = |(p, along): (V3, V3)| surface.normal(p).dot(along);
    let (here, there) = (slope(at), slope(next(step)));
    // It gets as deep as a parabola does that bends as much.
    here.abs() > GRAZE && here * here * step > 2.0 * WELD * (there - here).abs()
}

/// Whether two surfaces that cross at a point touch as well close by, for all that points that are one tell: on
/// one side of their edge they soon cross again, and are no deeper in one another before that. The tip of a cone
/// is on every line through it.
pub(crate) fn touch(on: [&Surface; 2], p: V3, long: f64) -> bool {
    let (n, m) = (on[0].normal(p), on[1].normal(p));
    let across = n.cross(m).cross(n).unit();
    let next = |side: f64| {
        move |step: f64| {
            let q = on[0].project(p + across * (side * step));
            let n = on[0].normal(q);
            let way = across * side;
            (q, (way - n * way.dot(n)).unit())
        }
    };
    on.iter().any(|s| matches!(s, Surface::Cone { o, .. } if o.dist(p) < WELD))
        || n.cross(m).len() < 1e-5
        || n.cross(m).len() < SMOOTH
            && [1.0, -1.0].iter().any(|&side| !goes_in(on[1], (p, across * side), next(side), long))
}

/// Whether a face has a point where an edge of the other solid goes through its surface. Where the face ends
/// just there they only touch, unless the two solids end in the same plane: then their outlines cross, or one
/// of the two goes on past that plane there and has the other inside.
fn crosses_in(rim: &Rim, two: &Side, face: u32, p: V3) -> bool {
    let flush = [Cell::new(false), Cell::new(false)];
    let level = |behind: &Rim, other: usize| {
        let (other, out) = behind.faces[other];
        if rim.is_convex() != behind.is_convex() {
            return false;
        }
        let same = rim.faces.map(|(s, outward)| s.same(other).is_some_and(|agree| agree == (out == outward)));
        flush.iter().zip(same).for_each(|(flush, same)| flush.set(flush.get() || same));
        same.contains(&true)
    };
    // If both are, the edge is along one of the other.
    two.holds(face, p, level) && !flush.iter().all(Cell::get)
}

/// The ends of the part of a line that is in a box, or of all of it.
fn clipped([s, t]: [V3; 2], bounds: &Bounds) -> [V3; 2] {
    let (a, d, low, high) = (s.array(), (t - s).array(), bounds.min.array(), bounds.max.array());
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for i in (0..3).filter(|&i| d[i].abs() > WELD) {
        let (p, q) = ((low[i] - a[i]) / d[i], (high[i] - a[i]) / d[i]);
        (from, to) = (from.max(p.min(q)), to.min(p.max(q)));
    }
    if from < to { [s.lerp(t, from), s.lerp(t, to)] } else { [s, t] }
}

/// Whether a cone goes through a face just below its tip where the result has no edge between them. There the
/// edge goes round the tip, or on to where the face ends.
fn pricks(one: &Side, two: &Side, rims: &Rims) -> bool {
    one.near.iter().any(|near| {
        let Surface::Cone { o, axis, half } = *near.surface() else { return false };
        let Some(long) = near.points().map(|p| p.dist(o)).max_by(f64::total_cmp) else { return false };
        near.points().any(|p| p.dist(o) <= WELD)
            // Where a circle round the tip has points that are one, the facets lose it.
            && two.near(&Bounds { min: o, max: o }, FINE).into_iter().any(|other| {
                let on = [near.surface(), other.surface()];
                let deep = on[1].dist(o);
                let n = on[1].normal(o);
                // No thinner than points that are one.
                deep.abs() * half.sin() > WELD
                    && near.points().filter(|p| p.dist(o) > WELD).any(|p| {
                        let along = (p - o).unit();
                        let far = -deep / n.dot(along);
                        let p = settle(o + along * far, &on);
                        let slope = on[0].normal(p).cross(on[1].normal(p)).len();
                        far > 0.0
                            && far < long
                            && (p - o).dot(axis) > 0.0
                            && on.iter().all(|s| s.dist(p).abs() < SETTLED)
                            && one.holds(near.facet.face, p, |_, _| false)
                            && two.holds(other.facet.face, p, |_, _| false)
                            && !rims.has(&on, p, PLACE / slope)
                    })
            })
    })
}

/// Whether two faces cross where the result has no edge between them. Such an edge ends where one of the two
/// does, which [`pierces`] finds, or it goes round.
fn skips(a: &Side, b: &Side, rims: &Rims) -> bool {
    a.near.iter().any(|one| {
        b.near(&one.bounds, 0.0).into_iter().any(|two| {
            let reach = one.slack + two.slack;
            let steep = one.facet.flat.n.cross(two.facet.flat.n).len() > STEEP;
            if steep || reach == 0.0 || one.clear(two, reach) || two.clear(one, reach) {
                return false;
            }
            let on = [one.surface(), two.surface()];
            if only_touch(on, one.bounds.centre(), one.bounds.size())
                || only_touch([on[1], on[0]], one.bounds.centre(), one.bounds.size())
            {
                return false;
            }
            let within = Bounds { min: one.bounds.min.max(two.bounds.min), max: one.bounds.max.min(two.bounds.max) };
            let centre = within.centre();
            // Half way as well, as two that lie the same way have their ends in the same place.
            let corners = [one, two].into_iter().filter(|n| n.slack > 0.0).flat_map(|n| n.points());
            let starts = corners.map(|p| p.max(within.min).min(within.max)).flat_map(|p| [p, p.lerp(centre, 0.5)]);
            starts.chain([centre]).any(|start| {
                let p = settle(start, &on);
                let slope = on[0].normal(p).cross(on[1].normal(p)).len();
                // Across the edge, on the first face.
                let n = on[0].normal(p);
                let across = n.cross(on[1].normal(p)).cross(n).unit();
                let next = |step: f64| {
                    let q = on[0].project(p + across * step);
                    let n = on[0].normal(q);
                    (q, (across - n * across.dot(n)).unit())
                };
                goes_in(on[1], (p, across), next, one.bounds.size().min(two.bounds.size()))
                    && on.iter().all(|s| s.dist(p).abs() < SETTLED)
                    && !on.iter().any(|s| matches!(s, Surface::Cone { o, .. } if o.dist(p) < WELD))
                    && !a.goes_on(one.facet.face, p)
                    && !b.goes_on(two.facet.face, p)
                    && !(ends_flush([(a, one.facet.face), (b, two.facet.face)], p, reach) && rims.between(&on))
                    && a.holds(one.facet.face, p, |_, _| false)
                    && b.holds(two.facet.face, p, |_, _| false)
                    && !rims.has(&on, p, PLACE / slope)
            })
        })
    })
}

/// Whether two surfaces, as far as `long` from a point, are nowhere deeper in one another than points that are
/// one. Those of a fillet and what it rounds are so, and looking for where they cross takes long.
fn only_touch(on: [&Surface; 2], at: V3, long: f64) -> bool {
    let level = |angle: f64, long: f64| angle * long < 0.1 * WELD;
    let deep = 0.5 * WELD;
    // From a point on an axis to another axis along it.
    let apart = |o: V3, axis: V3, to: V3| (to - o - axis * (to - o).dot(axis)).len();
    match on {
        [&Surface::Plane { o, n }, &Surface::Sphere { o: c, r }] => (c - o).dot(n).abs() > r - deep,
        [&Surface::Plane { o, n }, &Surface::Cylinder { o: c, axis, r }] => {
            let c = c + axis * (at - c).dot(axis);
            level(n.dot(axis).abs(), long) && (c - o).dot(n).abs() > r - deep
        }
        [&Surface::Plane { o, n }, &Surface::Torus { o: c, axis, major, minor }] => {
            level(n.cross(axis).len(), major + minor) && (c - o).dot(n).abs() > minor - deep
        }
        [&Surface::Cylinder { o, axis, r }, &Surface::Cylinder { o: c, axis: along, r: other }] => {
            let c = c + along * (at - c).dot(along);
            let far = apart(o, axis, c);
            level(axis.cross(along).len(), long) && (r + other - far).min(far - (r - other).abs()) < deep
        }
        [&Surface::Cylinder { o, axis, r }, &Surface::Torus { o: c, axis: along, major, minor }] => {
            level(axis.cross(along).len(), major + minor)
                && apart(o, axis, c) < 0.1 * WELD
                && (r - major).abs() > minor - deep
        }
        _ => false,
    }
}

/// Whether two faces both go on in one plane, and a point is no further from that than their facets. An edge
/// between the two ends there, but where along it is not to be told.
fn ends_flush([(a, f), (b, g)]: [(&Side, u32); 2], p: V3, reach: f64) -> bool {
    let (Some(first), Some(second)) = (a.smooth.get(&f), b.smooth.get(&g)) else { return false };
    let near = |s: &&&Surface| s.is_plane() && s.dist(p).abs() < reach;
    first.iter().filter(near).any(|s| second.iter().any(|t| s.same(t).is_some()))
}

/// Whether a flat face and another cross the other way than their facets do: where a face goes through
/// another and soon comes back, a point can end up on the wrong one of the two. Two round faces that nearly
/// touch can seem to do so where they do not.
fn flips(rim: &Rim) -> bool {
    let along = (rim.ends[1] - rim.ends[0]).unit();
    let of_facets = rim.normals[0].cross(rim.normals[1]).dot(along);
    let opposite = |p: V3| {
        let [n, m] = rim.faces.map(|(s, outward)| if outward { s.normal(p) } else { -s.normal(p) });
        let of_faces = n.cross(m).dot(along);
        of_facets * of_faces < 0.0 && of_facets.abs().min(of_faces.abs()) > VAGUE && of_faces.abs() < STEEP
    };
    let [p, q] = rim.ends.map(opposite);
    if p && q {
        return rim.faces.iter().any(|(s, _)| s.is_plane());
    }
    // Where an edge comes back closer beside itself than it bends, what is between two of its points can come to the
    // other part of it.
    let on = rim.faces.map(|(s, _)| s);
    let low = || rim.ends.iter().any(|&p| (VAGUE..STEEP).contains(&on[0].normal(p).cross(on[1].normal(p)).len()));
    !p && !q && rim.slack > WELD && low() && nodes_between(rim.ends, &on).any(opposite)
}

/// Whether an edge between a face of each solid has a point that is past where one of the two faces ends: they
/// cross on the facets, and not on the faces. `from` has where the facets had its points.
fn goes_past(sides: [&Side; 2], within: &Bounds, from: Option<&[V3]>, rims: &Rims) -> bool {
    // The faces of each solid that a face of the result can be a part of.
    let mut parts: FxMap<u32, [Vec<u32>; 2]> = FxMap::default();
    for (id, (surface, _)) in rims.list.iter().flat_map(|rim| rim.ids.into_iter().zip(rim.faces)) {
        parts.entry(id).or_insert_with(|| sides.map(|side| side.faces_on(surface)));
    }
    let past = |i: usize, id: u32, v: u32, p: V3| {
        let (side, faces) = (sides[i], &parts[&id][i]);
        // On the facets it is on the face. It is past the end only if there is one on the way from there.
        let mut can_be = from.is_none();
        if let Some(from) = from {
            side.rims.near(p, from[v as usize].dist(p) + PLACE, |rim| {
                can_be = can_be || rim.ids.iter().any(|id| faces.contains(id));
            });
        }
        can_be && !faces.iter().any(|&face| side.reaches(face, p))
    };
    // Two pieces of an edge have each point in common, and what is asked of a face there is the same.
    let mut known: FxMap<(u32, u32), bool> = FxMap::default();
    rims.list.iter().any(|rim| {
        let [f, g] = rim.ids.map(|id| &parts[&id]);
        // Of each solid one, and not one of both.
        let Some(i) = (0..2).find(|&i| f[1 - i].is_empty() && g[i].is_empty()) else { return false };
        // Where the two faces touch, where along them the edge ends is not to be told. Further away the two solids
        // have no part in it.
        let on = rim.faces.map(|(surface, _)| surface);
        let told = |p: V3| !touch(on, p, rim.ends[0].dist(rim.ends[1]));
        let [one, two] = [(i, rim.ids[0]), (1 - i, rim.ids[1])];
        rim.points.into_iter().zip(rim.ends).any(|(v, p)| {
            within.touches(&Bounds { min: p, max: p }, 0.0)
                && [one, two].into_iter().any(|(i, id)| *known.entry((id, v)).or_insert_with(|| past(i, id, v, p)))
                && told(p)
        })
    })
}

/// Whether a cone has its tip where its edges do not go round that, or the other way about: the facets can have
/// the tip on the wrong side of a cut.
fn misses_tip(solid: &Solid, facets: &[&Facet], exact: &[V3]) -> bool {
    let sides: BTreeSet<(u32, u32, u32)> = facets
        .iter()
        .filter(|f| matches!(solid.faces[f.face as usize].surface, Surface::Cone { .. }))
        .flat_map(|f| edges_of(&f.loops).map(|(a, b)| (f.face, a, b)))
        .collect();
    // How far the edges go round each, whether it has its tip, and whether that is on an edge.
    let mut turns: FxMap<u32, (f64, bool, bool)> = FxMap::default();
    for &(face, a, b) in &sides {
        let Surface::Cone { o, axis, .. } = solid.faces[face as usize].surface else { continue };
        let [p, q] = [a, b].map(|v| exact[v as usize] - o);
        let (turn, tip, ends) = turns.entry(face).or_default();
        let at_tip = p.len().min(q.len()) < WELD;
        *tip |= at_tip;
        if !sides.contains(&(face, b, a)) {
            let [p, q] = [p, q].map(|p| p - axis * p.dot(axis));
            *turn += p.cross(q).dot(axis).atan2(p.dot(q));
            *ends |= at_tip;
        }
    }
    turns.values().any(|&(turn, tip, ends)| !ends && (turn.abs() > PI) != tip)
}

/// Whether there is a body with nothing in it: all its facets come to lie on one another.
fn has_husk(solid: &Solid, facets: &[&Facet], exact: &[V3]) -> bool {
    // The facets that have a point in common are of one body.
    let mut sets = Sets::new(solid.points.len());
    for facet in facets {
        facet.loops.iter().flatten().for_each(|&v| sets.join(facet.loops[0][0], v));
    }
    let mut bodies: FxMap<u32, (f64, f64, usize)> = FxMap::default();
    for facet in facets {
        let first = exact[facet.loops[0][0] as usize];
        let twice = facet.twice_area(exact);
        let (volume, whole, count) = bodies.entry(sets.find(facet.loops[0][0])).or_default();
        *volume += twice.dot(first) / 6.0;
        *whole += twice.len() / 2.0;
        *count += 1;
    }
    bodies.retain(|_, (volume, area, _)| volume.abs() <= 0.5 * WELD * *area);
    // The rest of a body that goes on past these facets can hold more.
    !bodies.is_empty() && {
        let mut of = FxMap::<u32, usize>::default();
        for facet in &solid.facets {
            let body = facet.loops.iter().flatten().map(|&v| sets.find(v)).find(|body| bodies.contains_key(body));
            body.into_iter().for_each(|body| *of.entry(body).or_default() += 1);
        }
        bodies.iter().any(|(body, (_, _, count))| of[body] == *count)
    }
}

/// The surfaces of the faces that go on in one another.
fn smooth_edges(solid: &Solid) -> Vec<[&Surface; 2]> {
    let mut found: FxMap<(u32, u32), [&Surface; 2]> = FxMap::default();
    for ((a, b), faces) in sides_of_edges(solid, solid.facets.iter()) {
        let on = faces.map(|f| &solid.faces[f as usize].surface);
        let middle = solid.points[a as usize].lerp(solid.points[b as usize], 0.5);
        if on[0].normal(middle).cross(on[1].normal(middle)).len() < SMOOTH {
            found.insert(edge_key(faces[0], faces[1]), on);
        }
    }
    found.into_values().collect()
}

/// Whether a new edge goes from one place where its faces cross to another beside it. Where two such places
/// nearly meet the facets can join them the wrong way, and what holds together there falls apart.
fn goes_over(rims: &Rims, before: [&Rims; 2]) -> bool {
    let over = |rim: &Rim| {
        let across = rim.faces[0].0.normal(rim.middle).cross(rim.faces[1].0.normal(rim.middle));
        let along = (rim.ends[1] - rim.ends[0]).unit();
        across.len() > GRAZE && rim.slack > WELD && across.unit().dot(along).abs() < 0.5
    };
    let new = |rim: &Rim| !before.iter().any(|rims| rims.has(&rim.faces.map(|(s, _)| s), rim.middle, WELD));
    rims.list.iter().any(|rim| over(rim) && new(rim))
}

/// Whether a new edge has too few points for what is measured inside of it. Where two faces are almost along
/// each other it can go all round in the width of a facet or two.
fn is_rough(rims: &Rims, before: [&Rims; 2]) -> bool {
    let rough = |rim: &Rim| rim.slack > ROUGH * rim.ends[0].dist(rim.ends[1]) && rim.slack > WELD;
    let new = |rim: &Rim| !before.iter().any(|rims| rims.has(&rim.faces.map(|(s, _)| s), rim.middle, WELD));
    // Of each edge, how much of it is rough.
    let mut edges: FxMap<(u32, u32), [f64; 2]> = FxMap::default();
    for rim in rims.list.iter().filter(|rim| rough(rim) && new(rim)) {
        edges.entry(edge_key(rim.ids[0], rim.ids[1])).or_default()[0] += rim.ends[0].dist(rim.ends[1]);
    }
    if edges.is_empty() {
        return false;
    }
    for rim in &rims.list {
        if let Some(edge) = edges.get_mut(&edge_key(rim.ids[0], rim.ids[1])) {
            edge[1] += rim.ends[0].dist(rim.ends[1]);
        }
    }
    edges.values().any(|[rough, all]| 2.0 * rough > *all)
}

/// Whether a side of one of these facets runs the other way with its ends in their places.
fn turns(solid: &Solid, facets: &[&Facet], exact: &[V3]) -> bool {
    let along = |points: &[V3], a: u32, b: u32| points[b as usize] - points[a as usize];
    let turned = |(a, b)| along(&solid.points, a, b).dot(along(exact, a, b)) < 0.0;
    facets.iter().any(|f| edges_of(&f.loops).any(turned))
}

/// Whether one of these facets is all on a face beside it, or inside out. If not, their faces are not frayed.
fn can_be_frayed(solid: &Solid, facets: &[&Facet], rims: &Rims, exact: &[V3]) -> bool {
    let on = |rim: &Rim, i: usize| is_on(solid, facets[rim.facets[i] as usize], exact, rim.faces[1 - i].0);
    let apart = |rim: &&Rim| rim.faces[0].0.same(rim.faces[1].0).is_none();
    rims.list.iter().filter(apart).any(|rim| on(rim, 0) || on(rim, 1))
        || facets.iter().any(|f| turned_area(f, exact) <= 0.0)
}

/// How far the face of a facet can be from it.
pub(crate) fn slack(solid: &Solid, facet: &Facet) -> f64 {
    let surface = &solid.faces[facet.face as usize].surface;
    if surface.is_plane() {
        return 0.0;
    }
    let points: Vec<V3> = facet.loops[0].iter().map(|&v| solid.points[v as usize]).collect();
    let middle = points.iter().fold(V3::ZERO, |sum, &p| sum + p) * (1.0 / points.len() as f64);
    let sides = (0..points.len()).map(|i| points[i].lerp(points[(i + 1) % points.len()], 0.5));
    sides.chain([middle]).map(|p| BESIDE * surface.dist(p).abs()).fold(0.0, f64::max)
}

/// A facet with how far its face can be from it, and the box that has both.
struct Near<'a> {
    solid: &'a Solid,
    facet: &'a Facet,
    slack: f64,
    bounds: Bounds,
}

impl<'a> Near<'a> {
    /// The facets that can be where another solid is.
    fn all(solid: &'a Solid, other: &Bounds) -> Vec<Near<'a>> {
        let near = |facet: &'a Facet| {
            let bounds = solid.facet_bounds(facet);
            bounds.with_faces().touches(other, 0.0).then(|| {
                let slack = slack(solid, facet);
                Near { solid, facet, slack, bounds: bounds.wider(slack) }
            })
        };
        solid.facets.iter().filter_map(near).collect()
    }

    fn surface(&self) -> &'a Surface {
        &self.solid.faces[self.facet.face as usize].surface
    }

    fn points(&self) -> impl Iterator<Item = V3> + '_ {
        self.facet.loops[0].iter().map(|&v| self.solid.points[v as usize])
    }

    /// Whether another facet is further than this from the plane of this one, or meets it if this one is on a
    /// flat face: then its face does so too, and the facets know.
    fn clear(&self, other: &Near, reach: f64) -> bool {
        let dist = |p: V3| self.facet.flat.dist(p);
        let (low, high) = other
            .points()
            .map(dist)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), d| (low.min(d), high.max(d)));
        if low > reach || high < -reach {
            return true;
        }
        if self.slack > 0.0 || low.max(-high) > WELD {
            return false;
        }
        // It goes through, or has a whole side there.
        low < -WELD && high > WELD
            || low.min(-high) < -WELD && {
                let mut on = other.points().filter(|&p| dist(p).abs() <= WELD);
                let side = (on.next(), on.next());
                matches!(side, (Some(p), Some(q)) if dist(other.surface().project(p.lerp(q, 0.5))).abs() <= WELD)
            }
    }

    /// Whether a point is over the facet, or no further than `room` beside that.
    fn is_under(&self, p: V3, room: f64) -> bool {
        let axes = self.facet.flat.axes();
        let at = |&v: &u32| flatten(axes, self.solid.points[v as usize]);
        let loops: Vec<Vec<_>> = self.facet.loops.iter().map(|l| l.iter().map(at).collect()).collect();
        let (q, loops) = (flatten(axes, p), || loops.iter().map(Vec::as_slice));
        inside(q, loops()) || near_boundary(q, loops(), room + WELD)
    }
}

/// One of the solids, where the other is close.
struct Side<'a> {
    solid: &'a Solid,
    near: Vec<Near<'a>>,
    /// The faces those are of.
    faces: BTreeSet<u32>,
    boxes: Boxes,
    rims: Rims<'a>,
    /// What each face goes on in without an edge that can be seen.
    smooth: FxMap<u32, Vec<&'a Surface>>,
}

impl<'a> Side<'a> {
    fn new(solid: &'a Solid, near: Vec<Near<'a>>) -> Side<'a> {
        let facets: Vec<&Facet> = near.iter().map(|n| n.facet).collect();
        let boxes = Boxes::new(near.iter().map(|n| n.bounds).collect());
        let rims = Rims::of(solid, &settled_near(solid, &facets), &facets);
        let mut smooth: FxMap<u32, Vec<&Surface>> = FxMap::default();
        for rim in rims.list.iter().filter(|rim| rim.is_smooth(rim.middle)) {
            for i in 0..2 {
                let others = smooth.entry(rim.ids[i]).or_default();
                let other = rim.faces[1 - i].0;
                if !others.iter().any(|s| s.same(other).is_some()) {
                    others.push(other);
                }
            }
        }
        let faces = near.iter().map(|n| n.facet.face).collect();
        Side { solid, near, faces, boxes, rims, smooth }
    }

    fn near(&self, at: &Bounds, off: f64) -> Vec<&Near<'a>> {
        let mut found = Vec::new();
        self.boxes.near(at, off, |k| found.push(&self.near[k]));
        found
    }

    fn is_near(&self, at: &Bounds, off: f64) -> bool {
        self.boxes.is_near(at, off)
    }

    /// Whether a face goes on in another so close to a point that it could be on either. Where the two meet is
    /// not to be told then, and arcs of a sketch that follow each other can be not quite tangent.
    fn goes_on(&self, face: u32, p: V3) -> bool {
        self.smooth.get(&face).is_some_and(|others| others.iter().any(|s| s.dist(p).abs() < CLOSE))
    }

    /// The faces on a surface.
    fn faces_on(&self, surface: &Surface) -> Vec<u32> {
        let is_on = |face: &&u32| self.solid.faces[**face as usize].surface.same(surface).is_some();
        self.faces.iter().filter(is_on).copied().collect()
    }

    /// Whether a point on the surface of a face is on that face. If the face ends just there, `level` tells,
    /// from that edge and which of its faces is the one behind it.
    fn holds(&self, face: u32, p: V3, level: impl Fn(&Rim, usize) -> bool) -> bool {
        let ends = self.ends_before(face, p, WELD, level);
        // Outside of a round face there is some room between where one facet ends and the next begins.
        !ends.unwrap_or_else(|| !self.is_over(face, p, |slack| 0.1 * slack))
    }

    /// Whether a point on the surface of a face is on that face, or as good as.
    fn reaches(&self, face: u32, p: V3) -> bool {
        let ends = self.ends_before(face, p, PLACE, |_, _| true);
        let goes_on = || {
            // Where it goes on in another face its facets can end a little before it does, or a little after.
            let mut found = false;
            self.rims.near(p, PLACE, |rim| found = found || rim.ids.contains(&face));
            found || self.goes_on(face, p) || self.is_over(face, p, |slack| slack + PLACE)
        };
        ends.map_or_else(goes_on, |before| !before)
    }

    /// Whether a face ends before a point by its edges there, by more than `room`. None if it has none there.
    fn ends_before(&self, face: u32, p: V3, room: f64, level: impl Fn(&Rim, usize) -> bool) -> Option<bool> {
        let mut before = None;
        // Near an edge the facets do not tell.
        self.rims.near(p, 2.0 * WELD, |rim| {
            let along = rim.ends[1] - rim.ends[0];
            let inward = [rim.normals[0].cross(along), along.cross(rim.normals[1])];
            for i in (0..2).filter(|&i| rim.ids[i] == face) {
                let behind = rim.faces[1 - i];
                let into = behind.0.normal(rim.middle).dot(inward[i].unit());
                if into.abs() > SMOOTH {
                    let deep = behind.0.dist(p) * into.signum();
                    let holds = deep > room || deep > -room && level(rim, 1 - i);
                    before = Some(before == Some(true) || !holds);
                }
            }
        });
        before
    }

    /// Whether a point is over a facet of a face, or beside it by what `room` makes of how far that is from its face.
    fn is_over(&self, face: u32, p: V3, room: impl Fn(f64) -> f64) -> bool {
        self.near(&Bounds { min: p, max: p }, PLACE)
            .iter()
            .any(|n| n.facet.face == face && n.is_under(p, room(n.slack)))
    }
}

/// The corners of a result, in their exact places.
struct Corners {
    list: Vec<V3>,
    boxes: Boxes,
}

impl Corners {
    fn of(facets: &[&Facet], exact: &[V3]) -> Corners {
        let mut used: Vec<u32> = facets.iter().flat_map(|f| f.loops.iter().flatten().copied()).collect();
        used.sort_unstable();
        used.dedup();
        let list: Vec<V3> = used.into_iter().map(|v| exact[v as usize]).collect();
        let boxes = Boxes::new(list.iter().map(|&p| Bounds { min: p, max: p }).collect());
        Corners { list, boxes }
    }

    /// Whether one that is on all these surfaces is this near to a point.
    fn has(&self, on: &[&Surface], p: V3, off: f64) -> bool {
        let mut found = false;
        self.boxes.near(&Bounds { min: p, max: p }, off, |k| {
            let corner = self.list[k];
            found = found || corner.dist(p) <= off && on.iter().all(|s| s.dist(corner).abs() < WELD);
        });
        found
    }
}

/// A side between facets of two faces, and the piece of an edge it stands for.
struct Rim<'a> {
    points: [u32; 2],
    ends: [V3; 2],
    /// Whether a third face comes in there.
    corners: [bool; 2],
    ids: [u32; 2],
    /// Which of the facets.
    facets: [u32; 2],
    /// Their surfaces, and whether the normal of that is out of the solid.
    faces: [(&'a Surface, bool); 2],
    /// Those of the facets. The first has the side in its own direction.
    normals: [V3; 2],
    /// Where the edge is half way, and how far that is from the side.
    middle: V3,
    slack: f64,
    bounds: Bounds,
}

impl Rim<'_> {
    /// The direction of the edge.
    fn along(&self, p: V3) -> V3 {
        let across = self.faces[0].0.normal(p).cross(self.faces[1].0.normal(p));
        if across.len() > SMOOTH { across.unit() } else { (self.ends[1] - self.ends[0]).unit() }
    }

    /// Whether the solid is less than half of what is around the edge.
    fn is_convex(&self) -> bool {
        self.normals[0].cross(self.normals[1]).dot(self.ends[1] - self.ends[0]) > 0.0
    }

    /// Whether its faces go on in one another at a point.
    fn is_smooth(&self, p: V3) -> bool {
        self.faces[0].0.normal(p).cross(self.faces[1].0.normal(p)).len() < SMOOTH
    }

    /// How far from its place a corner can be on the edge, where that crosses a face with this slope. Between
    /// faces that go on in one another it can be anywhere across the edge.
    fn room(&self, p: V3, slope: f64) -> f64 {
        if self.is_smooth(p) { self.ends[0].dist(self.ends[1]) } else { PLACE / slope }
    }

    /// Whether a point where the two surfaces cross is on this piece.
    fn has(&self, p: V3) -> bool {
        let [s, t] = self.ends;
        let far = (p - s).dot(t - s) / (t - s).dot(t - s);
        (-1e-9..=1.0 + 1e-9).contains(&far) && p.dist(s.lerp(t, far)) <= BESIDE * self.slack + WELD
    }

    fn ends_at(&self, p: V3, off: f64) -> bool {
        self.ends.iter().zip(self.corners).any(|(end, corner)| corner && end.dist(p) <= off)
    }
}

struct Rims<'a> {
    list: Vec<Rim<'a>>,
    boxes: Boxes,
}

impl<'a> Rims<'a> {
    /// Those between some of the facets of a solid, with its points where `points` has them.
    fn of(solid: &'a Solid, points: &[V3], facets: &[&Facet]) -> Rims<'a> {
        // The sides that go down in number, and the first two faces at a point with whether there are more.
        let mut down: FxMap<(u32, u32), u32> = FxMap::default();
        down.reserve(2 * facets.len());
        let mut around = vec![([u32::MAX; 2], false); solid.points.len()];
        for (i, facet) in facets.iter().enumerate() {
            down.extend(edges_of(&facet.loops).filter(|(a, b)| a > b).map(|side| (side, i as u32)));
            for &v in facet.loops.iter().flatten() {
                let (two, more) = &mut around[v as usize];
                if two[0] == u32::MAX {
                    *two = [facet.face; 2];
                } else if two[0] == two[1] {
                    two[1] = facet.face;
                } else {
                    *more |= !two.contains(&facet.face);
                }
            }
        }
        let rim = |(i, p, q): (u32, u32, u32)| {
            let f = facets[i as usize];
            let j = *down.get(&(q, p)).filter(|&&j| facets[j as usize].face != f.face)?;
            let g = facets[j as usize];
            let ends = [p, q].map(|v| points[v as usize]);
            let surfaces = [f, g].map(|f| &solid.faces[f.face as usize].surface);
            let chord = ends[0].lerp(ends[1], 0.5);
            let middle = settle(chord, &surfaces);
            // Between faces that go on in one another the middle can be anywhere along the edge.
            let slack = middle.dist(chord).min(ends[0].dist(ends[1]));
            Some(Rim {
                points: [p, q],
                ends,
                corners: [p, q].map(|v| around[v as usize].1),
                ids: [f.face, g.face],
                facets: [i, j],
                faces: [(f, surfaces[0]), (g, surfaces[1])].map(|(f, s)| (s, s.normal(middle).dot(f.flat.n) > 0.0)),
                normals: [f.flat.n, g.flat.n],
                middle,
                slack,
                bounds: Bounds::of(ends.into_iter()).wider(slack),
            })
        };
        let up = |(i, facet): (usize, &&Facet)| {
            let sides = edges_of(&facet.loops).filter(|(p, q)| p < q);
            sides.map(|(p, q)| (i as u32, p, q)).collect::<Vec<_>>()
        };
        let list: Vec<Rim> = facets.iter().enumerate().flat_map(up).filter_map(rim).collect();
        let boxes = Boxes::new(list.iter().map(|rim| rim.bounds).collect());
        Rims { list, boxes }
    }

    /// Those with an edge that can be this near to a point.
    fn near(&self, p: V3, off: f64, mut each: impl FnMut(&Rim)) {
        self.boxes.near(&Bounds { min: p, max: p }, off, |k| {
            let rim = &self.list[k];
            if off_segment(p, rim.ends[0], rim.ends[1]) <= off + BESIDE * rim.slack {
                each(rim);
            }
        });
    }

    /// Whether an edge begins this near to a point where one between the first two surfaces goes through the
    /// third: between the third and one of those. The third can go on in another surface just there.
    fn begins(&self, on: &[&Surface; 3], own: usize, p: V3, off: f64) -> bool {
        let is = |s: &Surface, t: &Surface| s.same(t).is_some();
        let beyond = |t: &Surface| is(t, on[2]) || !is(t, on[1 - own]) && t.dist(p).abs() < WELD;
        let mut found = false;
        self.near(p, off, |rim| {
            let [(s, _), (t, _)] = &rim.faces;
            found = found || is(s, on[own]) && beyond(t) || is(t, on[own]) && beyond(s);
        });
        found
    }

    /// Whether there is an edge between two surfaces.
    fn between(&self, on: &[&Surface; 2]) -> bool {
        self.list.iter().any(|rim| on.iter().all(|s| rim.faces.iter().any(|(t, _)| s.same(t).is_some())))
    }

    /// Whether an edge that is on two surfaces is this near to a point. It can be one of another face that goes
    /// on in one of those.
    fn has(&self, on: &[&Surface; 2], p: V3, off: f64) -> bool {
        let mut found = false;
        self.near(p, off, |rim| found = found || on.iter().all(|s| s.dist(rim.middle).abs() < WELD));
        found
    }
}
