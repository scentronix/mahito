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

pub fn signed_area(points: impl Iterator<Item = V2> + Clone) -> f64 {
    let next = points.clone().cycle().skip(1);
    points.zip(next).map(|(a, b)| a.cross(b)).sum::<f64>() * 0.5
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

/// The bounded regions of an arrangement. The segments must meet only at their ends and be
/// distinct; ones that bound nothing (dangling ends) are ignored.
pub fn regions(points: &[V2], segments: &[(u32, u32)]) -> Vec<Region> {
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
    let (mut outers, mut holes) = (Vec::new(), Vec::new());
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
        let area = signed_area(cycle.iter().map(|&v| points[v as usize]));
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

/// The least and the greatest coordinates of some points.
fn box_round(points: &[V2]) -> (V2, V2) {
    let none = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
    points.iter().fold(none, |(min, max), p| (v2(min.x.min(p.x), min.y.min(p.y)), v2(max.x.max(p.x), max.y.max(p.y))))
}

/// Cuts simple loops with holes into triangles, by clipping ears after joining each hole to the
/// boundary around it. Returns point numbers, counter-clockwise.
pub fn triangulate(points: &[V2], region: &Region) -> Vec<[u32; 3]> {
    let at = |v: u32| points[v as usize];
    let mut ring = region.outer.clone();
    let mut holes: Vec<&Vec<u32>> = region.holes.iter().collect();
    let right = |hole: &Vec<u32>| hole.iter().map(|&v| at(v).x).fold(f64::MIN, f64::max);
    holes.sort_by(|a, b| right(b).total_cmp(&right(a)));
    for hole in holes {
        // Bridge from the hole's rightmost point to the nearest visible point of the ring.
        let Some(start) = (0..hole.len()).max_by(|&i, &j| at(hole[i]).x.total_cmp(&at(hole[j]).x)) else {
            continue;
        };
        let p = at(hole[start]);
        let mut order: Vec<usize> = (0..ring.len()).collect();
        order.sort_by(|&i, &j| at(ring[i]).dist(p).total_cmp(&at(ring[j]).dist(p)));
        let clear = |i: usize| {
            let q = at(ring[i]);
            let crosses = |a: V2, b: V2| {
                let (d, e) = (q - p, b - a);
                let (s1, s2) = (d.cross(a - p), d.cross(b - p));
                let (t1, t2) = (e.cross(p - a), e.cross(q - a));
                s1 * s2 < 0.0 && t1 * t2 < 0.0
            };
            let wedge = {
                let (a, b) = (at(ring[(i + ring.len() - 1) % ring.len()]), at(ring[(i + 1) % ring.len()]));
                let d = p - q;
                if (q - a).cross(b - q) >= 0.0 {
                    (b - q).cross(d) >= 0.0 && d.cross(a - q) >= 0.0
                } else {
                    !((a - q).cross(d) > 0.0 && d.cross(b - q) > 0.0)
                }
            };
            wedge
                && (0..ring.len()).all(|k| !crosses(at(ring[k]), at(ring[(k + 1) % ring.len()])))
                && (0..hole.len()).all(|k| !crosses(at(hole[k]), at(hole[(k + 1) % hole.len()])))
        };
        let i = order.iter().copied().find(|&i| clear(i)).unwrap_or(order[0]);
        let mut joined = Vec::with_capacity(ring.len() + hole.len() + 2);
        joined.extend_from_slice(&ring[..=i]);
        joined.extend((0..=hole.len()).map(|k| hole[(start + k) % hole.len()]));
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
    let turn = |a: usize, b: usize, c: usize| (at(ring[b]) - at(ring[a])).cross(at(ring[c]) - at(ring[b]));
    let mut left = n;
    let mut i = 0;
    let mut stuck = 0;
    while left > 3 {
        let (a, c) = (prev[i], next[i]);
        let ear = turn(a, i, c) > 0.0 && {
            let (pa, pb, pc) = (at(ring[a]), at(ring[i]), at(ring[c]));
            let mut ok = true;
            let mut k = next[c];
            while k != a {
                // Only a reflex corner can be inside.
                if turn(prev[k], k, next[k]) <= 0.0 && ring[k] != ring[a] && ring[k] != ring[i] && ring[k] != ring[c] {
                    let p = at(ring[k]);
                    if (pb - pa).cross(p - pa) >= 0.0
                        && (pc - pb).cross(p - pb) >= 0.0
                        && (pa - pc).cross(p - pc) >= 0.0
                    {
                        ok = false;
                        break;
                    }
                }
                k = next[k];
            }
            ok
        };
        // With nothing left that is clearly an ear, take what there is: a sliver at worst.
        if ear || stuck > left {
            if turn(a, i, c) != 0.0 || !ear {
                out.push([ring[a], ring[i], ring[c]]);
            }
            next[a] = c;
            prev[c] = a;
            left -= 1;
            stuck = 0;
            i = c;
        } else {
            stuck += 1;
            i = c;
        }
    }
    out.push([ring[prev[i]], ring[i], ring[next[i]]]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
