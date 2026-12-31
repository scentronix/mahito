//! Planar arrangements: the regions a set of segments cuts the plane into. Used for the pieces of
//! a facet in a boolean, and for the profiles of a sketch.

use crate::math::{V2, WELD, v2};

/// A region: its outer boundary counter-clockwise, its holes clockwise, as point numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub outer: Vec<u32>,
    pub holes: Vec<Vec<u32>>,
}

impl Region {
    pub fn loops(&self) -> impl Iterator<Item = &Vec<u32>> {
        std::iter::once(&self.outer).chain(&self.holes)
    }
}

/// Measured from one of the points: far from the origin, rounding is more than a small area.
pub fn signed_area(points: impl Iterator<Item = V2> + Clone) -> f64 {
    let Some(o) = points.clone().next() else { return 0.0 };
    let next = points.clone().cycle().skip(1);
    points.zip(next).map(|(a, b)| (a - o).cross(b - o)).sum::<f64>() * 0.5
}

/// Whether `p` is inside the loops taken together (even-odd), counting nothing on the boundary
/// in particular: use `near_boundary` where that matters.
pub fn inside<'a>(p: V2, loops: impl Iterator<Item = &'a [V2]>) -> bool {
    let mut odd = false;
    for points in loops {
        let mut a = match points.last() {
            Some(a) => *a,
            None => continue,
        };
        for &b in points {
            odd ^= right_of(p, a, b);
            a = b;
        }
    }
    odd
}

/// Whether the edge from `a` to `b` is met going right from `p`.
pub fn right_of(p: V2, a: V2, b: V2) -> bool {
    (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x
}

pub fn segment_distance(p: V2, a: V2, b: V2) -> f64 {
    let d = b - a;
    let len2 = d.dot(d);
    let t = if len2 > 0.0 { ((p - a).dot(d) / len2).clamp(0.0, 1.0) } else { 0.0 };
    p.dist(a + d * t)
}

pub fn near_boundary<'a>(p: V2, loops: impl Iterator<Item = &'a [V2]>, tolerance: f64) -> bool {
    for points in loops {
        let mut a = match points.last() {
            Some(a) => *a,
            None => continue,
        };
        for &b in points {
            if segment_distance(p, a, b) <= tolerance {
                return true;
            }
            a = b;
        }
    }
    false
}

/// A point well inside the loops: the middle of the widest stretch on a line between vertices.
pub fn interior_point(loops: &[Vec<V2>]) -> Option<V2> {
    let mut heights: Vec<f64> = loops.iter().flatten().map(|p| p.y).collect();
    heights.sort_by(f64::total_cmp);
    let mut bands: Vec<(f64, f64)> = heights.windows(2).map(|w| (w[1] - w[0], (w[0] + w[1]) * 0.5)).collect();
    bands.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut best: Option<(f64, V2)> = None;
    for (height, y) in bands.into_iter().take(6) {
        let mut xs: Vec<f64> = Vec::new();
        for points in loops {
            for (i, a) in points.iter().enumerate() {
                let b = points[(i + 1) % points.len()];
                if (a.y > y) != (b.y > y) {
                    xs.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for &[from, to] in xs.as_chunks::<2>().0 {
            let room = (to - from).min(height);
            if best.is_none_or(|(size, _)| room > size) {
                best = Some((room, V2 { x: (from + to) * 0.5, y }));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Every way round along the segments that keeps to the left, with the area in it: below zero for the
/// outside of what hangs together.
fn cycles(points: &[V2], segments: &[(u32, u32)]) -> Vec<(f64, Vec<u32>)> {
    let mut degree = vec![0u32; points.len()];
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); points.len()];
    for (s, &(a, b)) in segments.iter().enumerate() {
        degree[a as usize] += 1;
        degree[b as usize] += 1;
        around[a as usize].push(s as u32);
        around[b as usize].push(s as u32);
    }
    let mut dead = vec![false; segments.len()];
    let mut loose: Vec<u32> = (0..points.len() as u32).filter(|&v| degree[v as usize] == 1).collect();
    while let Some(v) = loose.pop() {
        for &s in &around[v as usize] {
            if !dead[s as usize] {
                dead[s as usize] = true;
                let (a, b) = segments[s as usize];
                for end in [a, b] {
                    degree[end as usize] -= 1;
                    if degree[end as usize] == 1 {
                        loose.push(end);
                    }
                }
            }
        }
    }

    // Half edges leaving each point, by angle. Half edge 2s runs along segment s, 2s+1 against.
    let from = |h: u32| {
        let (a, b) = segments[(h / 2) as usize];
        if h & 1 == 0 { a } else { b }
    };
    let mut leaving: Vec<Vec<(f64, u32)>> = vec![Vec::new(); points.len()];
    for (s, &(a, b)) in segments.iter().enumerate() {
        if !dead[s] {
            let d = points[b as usize] - points[a as usize];
            leaving[a as usize].push((d.angle(), 2 * s as u32));
            leaving[b as usize].push(((-d).angle(), 2 * s as u32 + 1));
        }
    }
    let mut place = vec![0u32; segments.len() * 2];
    for list in &mut leaving {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (i, (_, h)) in list.iter().enumerate() {
            place[*h as usize] = i as u32;
        }
    }

    // Each half edge has its region on the left: at its end, turn as far left as possible.
    let mut seen = vec![false; segments.len() * 2];
    let mut out = Vec::new();
    for start in 0..segments.len() as u32 * 2 {
        if seen[start as usize] || dead[(start / 2) as usize] {
            continue;
        }
        let mut cycle = Vec::new();
        let mut h = start;
        loop {
            seen[h as usize] = true;
            cycle.push(from(h));
            let twin = h ^ 1;
            let list = &leaving[from(twin) as usize];
            let i = place[twin as usize] as usize;
            h = list[(i + list.len() - 1) % list.len()].1;
            if h == start {
                break;
            }
        }
        out.push((signed_area(cycle.iter().map(|&v| points[v as usize])), cycle));
    }
    out
}

/// The bounded regions of an arrangement. The segments must meet only at their ends and be
/// distinct; ones that bound nothing (dangling ends) are ignored.
pub fn regions(points: &[V2], segments: &[(u32, u32)]) -> Vec<Region> {
    let (mut outers, mut holes) = (Vec::new(), Vec::new());
    for (area, cycle) in cycles(points, segments) {
        if area > 0.0 {
            outers.push((area, cycle));
        } else {
            holes.push(cycle);
        }
    }

    outers.sort_by(|a, b| a.0.total_cmp(&b.0));
    let shapes: Vec<Vec<V2>> =
        outers.iter().map(|(_, cycle)| cycle.iter().map(|&v| points[v as usize]).collect()).collect();
    let boxes: Vec<(V2, V2)> = shapes.iter().map(|shape| box_round(shape)).collect();
    let mut out: Vec<Region> = outers.into_iter().map(|(_, outer)| Region { outer, holes: Vec::new() }).collect();
    let mut last_hole = vec![usize::MAX; points.len()];
    for (h, hole) in holes.into_iter().enumerate() {
        hole.iter().for_each(|&v| last_hole[v as usize] = h);
        let p = points[hole[0] as usize];
        // The smallest region around it that it is not itself the outside of. Its box is asked first,
        // which is quick and rules out nearly all.
        let owner = (0..out.len()).find(|&i| {
            let (min, max) = boxes[i];
            min.x - WELD <= p.x
                && p.x <= max.x + WELD
                && min.y <= p.y
                && p.y <= max.y
                && inside(p, std::iter::once(shapes[i].as_slice()))
                && !out[i].outer.iter().any(|&v| last_hole[v as usize] == h)
        });
        if let Some(i) = owner {
            out[i].holes.push(hole);
        }
    }
    out
}

/// Whether an arrangement has all the regions that its segments bound, by Euler's count. It has not if some
/// cross without a point there, or if one is inside out that is wider than `room`.
pub fn adds_up(points: &[V2], segments: &[(u32, u32)], room: f64) -> bool {
    let mut part: Vec<usize> = (0..points.len()).collect();
    let root = |part: &mut Vec<usize>, v: u32| {
        let mut v = v as usize;
        while part[v] != v {
            part[v] = part[part[v]];
            v = part[v];
        }
        v
    };
    let mut closed = 0;
    for &(a, b) in segments {
        let (a, b) = (root(&mut part, a), root(&mut part, b));
        // Each that joins what was joined already closes one more.
        closed += usize::from(a == b);
        part[a] = b;
    }
    let mut outside: Vec<(usize, f64, bool)> = Vec::new();
    for (area, cycle) in cycles(points, segments) {
        if area > 0.0 {
            closed = closed.wrapping_sub(1);
            continue;
        }
        let ends = cycle.iter().zip(cycle.iter().cycle().skip(1));
        let round: f64 = ends.map(|(a, b)| points[*a as usize].dist(points[*b as usize])).sum();
        outside.push((root(&mut part, cycle[0]), area, -area < room * round));
    }
    // Of what hangs together the largest is the outside.
    outside.sort_by(|p, q| p.0.cmp(&q.0).then(p.1.total_cmp(&q.1)));
    let inner = outside.windows(2).filter(|w| w[0].0 == w[1].0).map(|w| w[1].2);
    inner.clone().all(|thin| thin) && closed == inner.count()
}

/// Whether no region lies in another by more than `room`.
pub fn apart(points: &[V2], regions: &[Region], room: f64) -> bool {
    let shapes: Vec<Vec<Vec<V2>>> =
        regions.iter().map(|r| r.loops().map(|l| l.iter().map(|&v| points[v as usize]).collect()).collect()).collect();
    let within: Vec<Option<V2>> = shapes.iter().map(|loops| interior_point(loops)).collect();
    shapes.iter().enumerate().all(|(i, loops)| {
        let (min, max) = box_round(&loops[0]);
        let round = || loops.iter().map(Vec::as_slice);
        let mut others = within.iter().enumerate().filter(|(k, _)| *k != i).filter_map(|(_, p)| *p);
        others.all(|p| {
            let near = min.x <= p.x && p.x <= max.x && min.y <= p.y && p.y <= max.y;
            !near || !inside(p, round()) || near_boundary(p, round(), room)
        })
    })
}

/// The least and the greatest coordinates of some points.
fn box_round(points: &[V2]) -> (V2, V2) {
    let none = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
    points.iter().fold(none, |(min, max), p| (v2(min.x.min(p.x), min.y.min(p.y)), v2(max.x.max(p.x), max.y.max(p.y))))
}

/// Which side of the line from `a` to `b` the point `c` is on: more than zero on the left, less on the
/// right, by as much as it is away times the length of the line.
fn side(a: V2, b: V2, c: V2) -> f64 {
    (a - c).cross(b - c)
}

/// What is this close to a line may be on it: rounding puts it on either side. No two points are so near.
const HAIR: f64 = WELD * 1e-3;

/// Cuts simple loops with holes into triangles, by clipping ears after joining each hole to the
/// boundary around it. Loops may touch at corners. Returns point numbers, counter-clockwise.
pub fn triangulate(points: &[V2], region: &Region) -> Vec<[u32; 3]> {
    let at = |v: u32| points[v as usize];
    // From left to right, and upwards where that is the same.
    let along = |a: V2, b: V2| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y));
    let beside = |ring: &[u32], i: usize| [ring[(i + ring.len() - 1) % ring.len()], ring[(i + 1) % ring.len()]].map(at);
    // Whether the region is seen from corner `i` of a loop when looking towards `to`.
    let opens = |ring: &[u32], i: usize, to: V2| {
        let ([a, b], q) = (beside(ring, i), at(ring[i]));
        if side(a, q, b) >= 0.0 {
            side(q, b, to) >= 0.0 && side(q, to, a) >= 0.0
        } else {
            !(side(q, a, to) > 0.0 && side(q, to, b) > 0.0)
        }
    };
    let mut ring = region.outer.clone();
    let mut holes: Vec<(V2, &Vec<u32>)> =
        region.holes.iter().filter_map(|h| Some((h.iter().map(|&v| at(v)).max_by(|a, b| along(*a, *b))?, h))).collect();
    holes.sort_by(|a, b| along(b.0, a.0));
    for (p, hole) in holes {
        // Bridge from the hole's rightmost point to the nearest visible point of the ring that is no
        // further left. All holes still to come are further left, so the bridge crosses none of them.
        let mut near: Vec<(f64, usize)> = (0..ring.len())
            .filter(|&i| along(at(ring[i]), p).is_ge())
            .map(|i| (at(ring[i]) - p, i))
            .map(|(d, i)| (d.dot(d), i))
            .collect();
        // Where holes touch, their outline comes by that point more than once.
        let tips: Vec<usize> = (0..hole.len()).filter(|&k| at(hole[k]) == p).collect();
        let fits = |i: usize, k: usize| {
            let q = at(ring[i]);
            if q != p {
                return opens(&ring, i, p) && opens(hole, k, q);
            }
            // The hole touches the ring, so each has to be where the other one opens.
            beside(hole, k).iter().all(|&to| opens(&ring, i, to))
                && beside(&ring, i).iter().all(|&to| opens(hole, k, to))
        };
        let clear = |q: V2| {
            let (low, high) = (p.y.min(q.y), p.y.max(q.y));
            (0..ring.len()).all(|k| {
                let (a, b) = (at(ring[k]), at(ring[(k + 1) % ring.len()]));
                let apart = a.x.max(b.x) < p.x || a.x.min(b.x) > q.x || a.y.max(b.y) < low || a.y.min(b.y) > high;
                apart || side(p, q, a) * side(p, q, b) >= 0.0 || side(a, b, p) * side(a, b, q) >= 0.0
            })
        };
        let mut found = None;
        while let Some(n) = (0..near.len()).min_by(|&a, &b| near[a].0.total_cmp(&near[b].0)) {
            let (_, i) = near.swap_remove(n);
            if let Some(&k) = tips.iter().find(|&&k| fits(i, k))
                && clear(at(ring[i]))
            {
                found = Some((i, k));
                break;
            }
        }
        // A hole that touches an edge can be a hair past it, and then sees nothing.
        let far = |i: &usize| at(ring[*i]).dist(p);
        let nearest = || Some(((0..ring.len()).min_by(|i, j| far(i).total_cmp(&far(j)))?, *tips.first()?));
        let Some((i, start)) = found.or_else(nearest) else { continue };
        let mut joined = Vec::with_capacity(ring.len() + hole.len() + 2);
        joined.extend_from_slice(&ring[..=i]);
        // A bridge without length needs no ends of its own.
        let ends = usize::from(at(ring[i]) == p);
        joined.extend((ends..=hole.len() - ends).map(|k| hole[(start + k) % hole.len()]));
        joined.extend_from_slice(&ring[i..]);
        ring = joined;
    }

    let mut out = Vec::with_capacity(ring.len());
    let n = ring.len();
    if n < 3 {
        return out;
    }
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    // The reflex corners from left to right, for only those can be inside an ear. No ear that is cut
    // off makes another corner one.
    let reflex = |i: usize| side(at(ring[prev[i]]), at(ring[i]), at(ring[next[i]])) <= 0.0;
    let mut spots: Vec<(V2, usize)> = (0..n).filter(|&i| reflex(i)).map(|i| (at(ring[i]), i)).collect();
    spots.sort_by(|a, b| along(a.0, b.0));
    let mut gone = vec![false; n];
    let mut left = n;
    let mut i = 0;
    let mut stuck = 0;
    while left > 3 {
        let (a, c) = (prev[i], next[i]);
        let (pa, pb, pc) = (at(ring[a]), at(ring[i]), at(ring[c]));
        let turn = side(pa, pb, pc);
        let ear = turn > 0.0 && {
            let (low, high) = (pa.y.min(pb.y).min(pc.y) - HAIR, pa.y.max(pb.y).max(pc.y) + HAIR);
            let (first, last) = (pa.x.min(pb.x).min(pc.x) - HAIR, pa.x.max(pb.x).max(pc.x) + HAIR);
            let [ab, bc, ca] = [pb - pa, pc - pb, pa - pc].map(|d| -HAIR * (d.x.abs() + d.y.abs()));
            let from = spots.partition_point(|(p, _)| p.x < first);
            !spots[from..].iter().take_while(|(p, _)| p.x <= last).any(|&(p, k)| {
                if p.y < low || p.y > high || gone[k] || k == i || p == pa || p == pc {
                    return false;
                }
                let (before, after) = (at(ring[prev[k]]), at(ring[next[k]]));
                if p == pb {
                    // The ring comes by this corner again: what it is round there may be in the ear.
                    let [(l, r), (m, o)] = [before, after].map(|to| (side(pb, pc, to), side(pb, to, pa)));
                    return l > 0.0 && r > 0.0 || m > 0.0 && o > 0.0 || l.min(r).min(m).min(o) >= 0.0;
                }
                side(pa, pb, p) >= ab && side(pb, pc, p) >= bc && side(pc, pa, p) >= ca && side(before, p, after) <= 0.0
            })
        };
        // Where loops touch, the ring can fold back on itself, with nothing in between.
        let flat = !ear && turn.abs() <= HAIR * (pa - pb).len().max((pc - pb).len());
        let folded = flat && (pa - pb).dot(pc - pb) > 0.0;
        // With no ear left, what is flat covers nothing it should not. Anything else is a last resort.
        if ear || folded || (flat && stuck > left) || stuck > 2 * left {
            next[a] = c;
            prev[c] = a;
            gone[i] = true;
            left -= 1;
            stuck = 0;
            if pa == pc {
                next[a] = next[c];
                prev[next[c]] = a;
                // What two corners were round is now round one, which can be reflex.
                spots.insert(spots.partition_point(|(p, _)| p.x < pa.x), (pa, a));
                gone[c] = true;
                left -= 1;
            } else {
                out.push([ring[a], ring[i], ring[c]]);
            }
            i = next[a];
            if spots.len() > 2 * left {
                spots.retain(|(_, k)| !gone[*k]);
            }
        } else {
            stuck += 1;
            i = c;
        }
    }
    if left == 3 {
        out.push([ring[prev[i]], ring[i], ring[next[i]]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_in_another_is_not_apart_from_it() {
        let square = |at: f64, r: f64| [v2(at - r, -r), v2(at + r, -r), v2(at + r, r), v2(at - r, r)];
        let points: Vec<V2> = square(0.0, 2.0).into_iter().chain(square(0.0, 1.0)).chain(square(4.0, 2.0)).collect();
        let region = |at: u32, holes: Vec<Vec<u32>>| Region { outer: (at..at + 4).collect(), holes };
        assert!(apart(
            &points,
            &[region(0, vec![vec![7, 6, 5, 4]]), region(4, Vec::new()), region(8, Vec::new())],
            1e-6
        ));
        assert!(!apart(&points, &[region(0, Vec::new()), region(4, Vec::new())], 1e-6));
    }

    #[test]
    fn a_crossing_without_a_point_does_not_add_up() {
        let mut points = vec![v2(0.0, 0.0), v2(2.0, 0.0), v2(2.0, 2.0), v2(0.0, 2.0)];
        let mut segments = vec![(0, 1), (1, 2), (2, 3), (0, 3), (0, 2)];
        let up = |points: &[V2], segments: &[(u32, u32)]| adds_up(points, segments, 1e-6);
        assert!(up(&points, &segments));
        segments.push((1, 3));
        assert!(!up(&points, &segments));
        points.push(v2(1.0, 1.0));
        segments.splice(4.., [(0, 4), (2, 4), (1, 4), (3, 4)]);
        assert!(up(&points, &segments));
        // One apart from the others, and one that ends nowhere.
        points.extend([v2(5.0, 0.0), v2(6.0, 0.0), v2(5.0, 1.0), v2(9.0, 9.0)]);
        segments.extend([(5, 6), (6, 7), (5, 7), (7, 8)]);
        assert!(up(&points, &segments));
    }

    #[test]
    fn nested_squares_make_a_ring_and_a_core() {
        let square = |r: f64| [v2(-r, -r), v2(r, -r), v2(r, r), v2(-r, r)];
        let points: Vec<V2> = square(2.0).into_iter().chain(square(1.0)).collect();
        let mut segments: Vec<(u32, u32)> = (0..4).map(|i| (i, (i + 1) % 4)).collect();
        segments.extend((0..4).map(|i| (4 + i, 4 + (i + 1) % 4)));
        segments.push((0, 4)); // a bridge between them bounds nothing on its own
        let found = regions(&points, &segments[..8]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].holes.len(), 0);
        assert_eq!(found[1].holes.len(), 1);
        let area: f64 =
            triangulate(&points, &found[1]).iter().map(|t| signed_area(t.iter().map(|&v| points[v as usize]))).sum();
        assert!((area - 12.0).abs() < 1e-12);
    }

    #[test]
    fn triangles_stay_in_an_outline_with_corners_in_line() {
        // At a slant rounding puts corners that are in line on either side of the line.
        let (sin, cos) = 1.554f64.sin_cos();
        let half_units = "0,2 1,1 2,2 3,3 4,2 2,2 2,0 3,1 4,0 5,1 6,0 8,0 8,2 7,1 6,2 5,3 6,4 5,5 4,4 2,4 1,3 0,4";
        let half = |text: &str| text.parse::<f64>().unwrap() * 0.5;
        let points: Vec<V2> = half_units
            .split(' ')
            .map(|corner| corner.split_once(',').unwrap())
            .map(|(x, y)| (half(x), half(y)))
            .map(|(x, y)| v2(x * cos - y * sin, x * sin + y * cos))
            .collect();
        let found = triangulate(&points, &Region { outer: (0..22).collect(), holes: Vec::new() });
        let areas: Vec<f64> = found.iter().map(|t| signed_area(t.iter().map(|&v| points[v as usize]))).collect();
        assert!(areas.iter().all(|area| *area > -1e-12), "{areas:?}");
        assert!((areas.iter().sum::<f64>() - signed_area(points.iter().copied())).abs() < 1e-12);
    }

    #[test]
    fn loose_ends_are_ignored() {
        let points = [v2(0.0, 0.0), v2(1.0, 0.0), v2(0.0, 1.0), v2(3.0, 3.0), v2(4.0, 3.0)];
        let found = regions(&points, &[(0, 1), (1, 2), (2, 0), (1, 3), (3, 4)]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].outer.len(), 3);
    }

    #[test]
    fn an_interior_point_is_inside() {
        let c: Vec<V2> =
            [(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (1.0, 1.0), (1.0, 3.0), (4.0, 3.0), (4.0, 4.0), (0.0, 4.0)]
                .iter()
                .map(|&(x, y)| v2(x, y))
                .collect();
        let p = interior_point(std::slice::from_ref(&c)).unwrap();
        assert!(inside(p, std::iter::once(c.as_slice())));
    }
}
