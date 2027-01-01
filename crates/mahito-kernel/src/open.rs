//! Builds bodies of surfaces from curves: what [`crate::build`] makes, without the ends.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use crate::build::{Curve, Ends, Loop, Registry, crosses_axis, joined, leaning, loop_area, note_back};
use crate::build::{offset_loop, push_facet, ranked, reversed, side, tangents, turned};
use crate::math::{Frame, V2, V3, WELD, v2, v3};
use crate::solid::{Face, Facet, FxMap, KernelError, Label, Pool, Result, Rims, Solid, edge_key, edges_of};
use crate::surface::Surface;

/// Curves that go on in one another. The faces they sweep look to the right of the way they run.
#[derive(Clone, Debug)]
pub struct Chain {
    pub curves: Loop,
    /// What the edges at its first and its last point end at is called. None if it closes.
    pub ends: Option<[Label; 2]>,
    /// Whether the edges at those run against the way it is swept.
    pub turned: [bool; 2],
}

impl Chain {
    /// With lines in one line, and arcs of one circle, that follow each other as one curve.
    pub fn joined(self) -> Chain {
        Chain { curves: joined(self.curves, self.ends.is_none()), ..self }
    }

    pub fn reversed(&self) -> Chain {
        let (ends, [first, last]) = (self.ends.clone().map(|[first, last]| [last, first]), self.turned);
        Chain { curves: reversed(&self.curves), ends, turned: [last, first] }
    }

    /// The area it goes round counter-clockwise, closed by a line from its last point to its first.
    pub fn area(&self) -> f64 {
        let [first, last] = self.tips();
        loop_area(&self.curves) + last.cross(first) * 0.5
    }

    /// Its first and its last point.
    pub fn tips(&self) -> [V2; 2] {
        let n = self.curves.len();
        [self.curves[0].0.at(0.0), self.curves[n - 1].0.at(1.0)]
    }

    /// Seen in other coordinates of its plane. From the other side it runs the other way, for its faces to look to the
    /// same side.
    pub fn mapped(&self, map: impl Fn(V2) -> V2 + Copy, mirrored: bool) -> Chain {
        let curves = self.curves.iter().map(|(c, label)| (c.mapped(map, mirrored), label.clone())).collect();
        let out = Chain { curves, ends: self.ends.clone(), turned: self.turned };
        if mirrored { out.reversed() } else { out }
    }

    fn check(&self) -> Result<()> {
        let apart = |pair: &[(Curve, Label)]| pair[0].0.at(1.0).dist(pair[1].0.at(0.0)) > 1e-5;
        let [first, last] = self.tips();
        if self.curves.windows(2).any(apart) || (self.ends.is_none() && first.dist(last) > 1e-5) {
            return Err(KernelError::Impossible("The curves do not go on in one another.".into()));
        }
        Ok(())
    }

    /// Where it ends, if it does, as the number of the point there, which way it runs there, and which way along
    /// `swept` the edge does.
    fn ways(&self, last: usize, swept: V3) -> impl Iterator<Item = (usize, V2, V2, V3, &Label)> {
        let n = self.curves.len();
        let [first, end] = self.tips();
        let ways = [(0, first, tangents(&self.curves[0].0).0), (last, end, tangents(&self.curves[n - 1].0).1)];
        let runs = self.turned.map(|turned| if turned { -swept } else { swept });
        let ends = self.ends.iter().flatten().zip(runs);
        ways.into_iter().zip(ends).map(|((k, p, along), (label, run))| (k, p, along, run, label))
    }

    /// Its points, each with the curve that leaves it, and the last one too if it is open.
    fn points(&self, first: usize, mut stops: impl FnMut(&Curve) -> Vec<f64>) -> Vec<(V2, usize)> {
        let mut out = Vec::new();
        for (i, (curve, _)) in self.curves.iter().enumerate() {
            let ts = stops(curve);
            out.extend(ts[..ts.len() - 1].iter().map(|&t| (curve.at(t), first + i)));
        }
        if self.ends.is_some() {
            out.push((self.tips()[1], first + self.curves.len() - 1));
        }
        out
    }
}

/// A body of these facets that ends where `rims` says so, at one of the faces after the first so many or of the tips
/// after those. Of the rims only those count that have nothing on the other side.
fn bounded(
    points: Vec<V3>,
    facets: Vec<Facet>,
    mut faces: Vec<Face>,
    sides: usize,
    rims: BTreeMap<(u32, u32), u32>,
    tips: Vec<Face>,
) -> Result<Solid> {
    let mut beyond = faces.split_off(sides);
    beyond.extend(tips);
    let mut count: FxMap<(u32, u32), u32> = FxMap::default();
    for (a, b) in facets.iter().flat_map(|f| edges_of(&f.loops)) {
        *count.entry(edge_key(a, b)).or_default() += 1;
    }
    let rims = rims.into_iter().filter(|(side, _)| count.get(side) == Some(&1));
    let sides = rims.map(|(side, at)| (side, at - sides as u32)).collect();
    let solid = Solid { points, facets, faces, open: Some(Box::new(Rims { beyond, sides })) }.dissolve();
    solid.check()?;
    Ok(solid)
}

/// The surfaces that chains in `plane` sweep between two heights over it. `taper` leans them by that angle towards the
/// side they look to.
pub fn strip(
    registry: &mut Registry,
    plane: &Frame,
    chains: &[Chain],
    [from, to]: [f64; 2],
    taper: f64,
    ends: &Ends,
) -> Result<Solid> {
    if (to - from).abs() < WELD {
        return Err(KernelError::Impossible("The extrusion has no height.".into()));
    }
    let (from, to) = (from.min(to), from.max(to));
    let grow = if taper.abs() > 1e-12 { (to - from) * taper.tan() } else { 0.0 };
    let (mut faces, mut tips) = (Vec::new(), Vec::new());
    let (mut pool, mut facets, mut rims) = (Pool::default(), Vec::new(), BTreeMap::new());
    let sides: usize = chains.iter().map(|c| c.curves.len()).sum();
    for chain in chains {
        chain.check()?;
        let first = faces.len();
        let far =
            if grow == 0.0 { chain.curves.clone() } else { offset_loop(&chain.curves, grow, chain.ends.is_none())? };
        for (curve, label) in &chain.curves {
            let face = if grow == 0.0 { side(plane, curve, label) } else { leaning(plane, curve, label, from, taper) };
            let swept_back = ends.up.dot(plane.y) < 0.0 && matches!(curve, Curve::Arc { .. }) && !curve.is_circle();
            faces.push(if swept_back { Face { up: V3::ZERO, ..face } } else { face });
        }
        let low = chain.points(first, |c| registry.stops(plane, c));
        let far = Chain { curves: far, ..chain.clone() };
        // At the same fractions of each curve, for the facets between the two to be flat.
        let mut own = chain.curves.iter();
        let high = far.points(first, |_| own.next().map_or_else(Vec::new, |(c, _)| registry.stops(plane, c)));
        let mut ring = |points: &[(V2, usize)], height: f64| -> Vec<u32> {
            points.iter().map(|(p, _)| pool.add(plane.at(*p) + plane.z * height)).collect()
        };
        let (bottom, top) = (ring(&low, from), ring(&high, to));
        let n = low.len();
        for i in 0..if chain.ends.is_some() { n - 1 } else { n } {
            let j = (i + 1) % n;
            push_facet(&mut facets, &pool, vec![bottom[i], bottom[j], top[j], top[i]], low[i].1 as u32);
            rims.insert(edge_key(bottom[i], bottom[j]), sides as u32);
            rims.insert(edge_key(top[i], top[j]), sides as u32 + 1);
        }
        for (k, p, along, run, label) in chain.ways(n - 1, plane.z) {
            let surface = Surface::Plane { o: plane.at(p), n: plane.dir(v3(along.x, along.y, 0.0)) };
            rims.insert(edge_key(bottom[k], top[k]), (sides + 2 + tips.len()) as u32);
            tips.push(Face { run, ..Face::new(surface, false, label.clone()) });
        }
    }
    for (height, n, label) in [(from, -plane.z, &ends.start), (to, plane.z, &ends.end)] {
        faces.push(Face::new(Surface::Plane { o: plane.o + plane.z * height, n }, false, label.clone()));
    }
    let faces = ranked(faces, sides, ends, plane.z);
    bounded(pool.points, facets, faces, sides, rims, tips)
}

/// The surfaces that chains sweep round an axis, in the coordinates that [`crate::revolve`] has them in. There what a
/// turn by a positive angle makes looks to the right of the way they run too.
pub fn spin(
    registry: &mut Registry,
    axis: &Frame,
    chains: &[Chain],
    start: f64,
    sweep: f64,
    ends: &Ends,
) -> Result<Solid> {
    if sweep.abs() < 1e-9 {
        return Err(KernelError::Impossible("The revolution has no angle.".into()));
    }
    let turning = axis.z * sweep.signum();
    let back = sweep < 0.0;
    let (start, sweep) = if back { (start + sweep, -sweep) } else { (start, sweep) };
    let full = sweep > TAU - 1e-9;
    let frame = Registry::frame(axis.o, axis.z);
    let sign = frame.z.dot(axis.z).signum();
    let zero = frame.local_dir(axis.x);
    let shift = zero.y.atan2(zero.x);
    let angles = registry.divide(axis.o, axis.z, [0.0; 3], shift + sign * start, sign * if full { TAU } else { sweep });
    let angles: Vec<f64> = angles.iter().map(|a| sign * (a - shift)).collect();
    let steps = angles.len() - 1;
    let place = |p: V2, k: usize| {
        let r = if p.x.abs() < WELD { 0.0 } else { p.x };
        let (s, c) = angles[if full && k == steps { 0 } else { k }].sin_cos();
        axis.point(v3(r * c, r * s, p.y))
    };

    let (mut faces, mut tips, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    let (mut pool, mut facets, mut rims) = (Pool::default(), Vec::new(), BTreeMap::new());
    let sides: usize = chains.iter().map(|c| c.curves.len()).sum();
    for chain in chains {
        chain.check()?;
        let on_axis = |(c, _): &(Curve, Label)| [0.0, 0.5, 1.0].iter().all(|t| c.at(*t).x.abs() < WELD);
        if crosses_axis(chain.curves.iter().map(|(c, _)| c)) || chain.curves.iter().all(on_axis) {
            return Err(KernelError::Impossible("The profile crosses the axis it turns about.".into()));
        }
        let first = faces.len();
        faces.extend(chain.curves.iter().map(|(curve, label)| turned(axis, curve, label)));
        let points = chain.points(first, |c| registry.tube_stops(axis, c));
        let rings: Vec<Vec<u32>> =
            (0..=steps).map(|k| points.iter().map(|(p, _)| pool.add(place(*p, k))).collect()).collect();
        let n = points.len();
        for i in 0..if chain.ends.is_some() { n - 1 } else { n } {
            let j = (i + 1) % n;
            for (here, there) in rings.iter().zip(&rings[1..]) {
                push_facet(&mut facets, &pool, vec![here[i], there[i], there[j], here[j]], points[i].1 as u32);
            }
            if !full {
                rims.insert(edge_key(rings[0][i], rings[0][j]), (sides + usize::from(back)) as u32);
                rims.insert(edge_key(rings[steps][i], rings[steps][j]), (sides + usize::from(!back)) as u32);
            }
        }
        for (k, p, along, run, label) in chain.ways(n - 1, turning).filter(|(_, p, ..)| p.x > WELD) {
            // Square to the surface all the way round.
            let across = Curve::Line { a: p, b: p + v2(along.y, -along.x) };
            for (here, there) in rings.iter().zip(&rings[1..]) {
                rims.insert(edge_key(here[k], there[k]), (sides + 2 + tips.len()) as u32);
            }
            tips.push(Face { run, ..turned(axis, &across, label) });
        }
        lines.push((points, rings));
    }
    for (k, label, out) in [(0, &ends.start, -1.0), (steps, &ends.end, 1.0)] {
        // The start is where the chain is, whichever way it turns from there.
        let (k, out) = if back { (steps - k, -out) } else { (k, out) };
        let (s, c) = angles[k].sin_cos();
        faces.push(Face::new(Surface::Plane { o: axis.o, n: axis.dir(v3(-s, c, 0.0)) * out }, false, label.clone()));
    }
    let mut faces = ranked(faces, sides, ends, turning);
    for (points, rings) in lines.iter().filter(|_| !full) {
        let ring = |k: usize| -> Vec<V3> { rings[k].iter().map(|&v| pool.points[v as usize]).collect() };
        let (low, high) = (ring(0), ring(steps));
        note_back(&mut faces, std::slice::from_ref(points), if back { [&high, &low] } else { [&low, &high] });
    }
    bounded(pool.points, facets, faces, sides, rims, tips)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::build::Ways;
    use crate::{Brep, Keep};

    fn ends() -> Ends {
        Ends { start: "start".into(), end: "end".into(), ranks: [-1, 1], ways: Ways::RANKS, up: V3::ZERO }
    }

    fn lines(at: &[(f64, f64)], closed: bool) -> Chain {
        let p: Vec<V2> = at.iter().map(|(x, y)| v2(*x, *y)).collect();
        let count = if closed { p.len() } else { p.len() - 1 };
        let line = |i: usize| (Curve::Line { a: p[i], b: p[(i + 1) % p.len()] }, format!("l{i}").into());
        let ends = (!closed).then(|| ["first".into(), "last".into()]);
        Chain { curves: (0..count).map(line).collect(), ends, turned: [false; 2] }
    }

    fn straight(chain: &Chain, height: f64, taper: f64) -> Solid {
        let ends = Ends { ranks: if taper == 0.0 { [-1, 1] } else { [-1, -1] }, ..ends() };
        let chains = std::slice::from_ref(chain);
        strip(&mut Registry::default(), &Frame::WORLD, chains, [0.0, height], taper, &ends).unwrap()
    }

    fn round(chain: &Chain, angle: f64) -> Solid {
        spin(&mut Registry::default(), &Frame::WORLD, std::slice::from_ref(chain), 0.0, angle, &ends()).unwrap()
    }

    #[track_caller]
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} is not {b}");
    }

    /// The edges as Fusion has them: what they are, how many faces they have, and where they begin and end.
    #[track_caller]
    fn has_edges(b: &Brep, want: &[(&str, usize, [f64; 3], [f64; 3])]) {
        let tell = |kind: &str, faces: usize, from: V3, to: V3| {
            let at = |p: V3| p.array().map(|x| format!("{:.5}", x + 0.0).replace("-0.00000", "0.00000")).join(" ");
            format!("{kind} of {faces}: {} to {}", at(from), at(to))
        };
        let vertex = |v: u32| b.vertices[v as usize];
        let own = b
            .edges
            .iter()
            .map(|e| tell(e.kind(), if e.rim.is_some() { 1 } else { 2 }, vertex(e.vertices[0]), vertex(e.vertices[1])));
        let v = |p: &[f64; 3]| v3(p[0], p[1], p[2]);
        let (mut own, mut want): (Vec<_>, Vec<_>) =
            (own.collect(), want.iter().map(|(kind, n, p, q)| tell(kind, *n, v(p), v(q))).collect());
        own.sort();
        want.sort();
        assert_eq!(own, want);
    }

    #[test]
    fn an_angle_is_extruded_as_in_fusion() {
        let solid = straight(&lines(&[(0.0, 0.0), (4.0, 0.0), (4.0, 3.0)], false), 2.0, 0.0);
        let b = Brep::of(&solid);
        assert_eq!((b.volume, b.centre, b.faces.len(), b.vertices.len()), (0.0, V3::ZERO, 2, 6));
        close(b.area, 14.0);
        assert!(b.bounds.max.dist(v3(4.0, 3.0, 2.0)) < 1e-9);
        assert!(b.normal(0, V3::ZERO).dist(-V3::Y) < 1e-12 && b.normal(1, v3(4.0, 1.0, 1.0)).dist(V3::X) < 1e-12);
        let line = "Line3D";
        has_edges(
            &b,
            &[
                (line, 1, [4.0, 0.0, 0.0], [4.0, 3.0, 0.0]),
                (line, 1, [4.0, 3.0, 0.0], [4.0, 3.0, 2.0]),
                (line, 1, [4.0, 0.0, 2.0], [4.0, 3.0, 2.0]),
                (line, 2, [4.0, 0.0, 0.0], [4.0, 0.0, 2.0]),
                (line, 1, [0.0, 0.0, 0.0], [4.0, 0.0, 0.0]),
                (line, 1, [0.0, 0.0, 2.0], [4.0, 0.0, 2.0]),
                (line, 1, [0.0, 0.0, 0.0], [0.0, 0.0, 2.0]),
            ],
        );
        for face in &b.faces {
            assert_eq!(face.loops.iter().map(Vec::len).collect::<Vec<_>>(), [4]);
        }
        let names: Vec<[&str; 2]> = (0..b.edges.len()).map(|e| b.sides(e).map(|f| &*f.label)).collect();
        for pair in [["start", "l0"], ["first", "l0"], ["end", "l1"], ["last", "l1"]] {
            assert!(names.iter().any(|names| names.iter().all(|name| pair.contains(name))), "{pair:?} in {names:?}");
        }
        let mut bytes = Vec::new();
        solid.put(&mut bytes);
        assert!(Solid::take(&mut &bytes[..]).unwrap().is_exactly(&solid));
        assert!((0..bytes.len()).all(|cut| Solid::take(&mut &bytes[..cut]).is_none()));
    }

    #[test]
    fn a_taper_leans_to_the_side_it_looks_to() {
        let taper = 10f64.to_radians();
        let b = Brep::of(&straight(&lines(&[(0.0, 0.0), (4.0, 0.0), (4.0, 3.0)], false), 1.0, taper));
        close(b.area, 7.287_033_391_805);
        let (line, far) = ("Line3D", [4.0 + taper.tan(), -taper.tan(), 1.0]);
        has_edges(
            &b,
            &[
                (line, 2, [4.0, 0.0, 0.0], far),
                (line, 1, [far[0], 3.0, 1.0], far),
                (line, 1, [4.0, 0.0, 0.0], [4.0, 3.0, 0.0]),
                (line, 1, [4.0, 3.0, 0.0], [far[0], 3.0, 1.0]),
                (line, 1, far, [0.0, far[1], 1.0]),
                (line, 1, [0.0, 0.0, 0.0], [0.0, far[1], 1.0]),
                (line, 1, [0.0, 0.0, 0.0], [4.0, 0.0, 0.0]),
            ],
        );
        let arc = Curve::Arc { c: v2(0.0, 0.0), r: 2.0, start: 0.0, sweep: PI };
        let arc = Chain {
            curves: vec![(arc, "arc".into())],
            ends: Some(["first".into(), "last".into()]),
            turned: [false; 2],
        };
        let b = Brep::of(&straight(&arc, 1.0, taper));
        assert_eq!((b.faces.len(), b.edges.len(), b.surface(0).free().is_none()), (1, 4, true));
        close(b.area, PI * (4.0 + taper.tan()) / 2.0 / taper.cos());
    }

    #[test]
    fn what_closes_has_no_ends_and_still_holds_nothing() {
        let b = Brep::of(&straight(&lines(&[(0.0, 0.0), (3.0, 0.0), (3.0, 2.0), (0.0, 2.0)], true), 2.0, 0.0));
        close(b.area, 20.0);
        assert_eq!((b.faces.len(), b.edges.len(), b.edges.iter().filter(|e| e.rim.is_some()).count()), (4, 12, 8));
        let arc = Curve::Arc { c: v2(0.0, 1.0), r: 1.0, start: -PI / 2.0, sweep: PI };
        let ball = Chain {
            curves: vec![(arc, "arc".into())],
            ends: Some(["first".into(), "last".into()]),
            turned: [false; 2],
        };
        let b = Brep::of(&round(&ball, TAU));
        assert_eq!((b.faces.len(), b.edges.len(), b.volume), (1, 0, 0.0));
        close(b.area, 4.0 * PI);
        let can = lines(&[(0.0, 0.0), (2.0, 0.0), (2.0, 3.0), (0.0, 3.0)], false);
        let b = Brep::of(&round(&can, TAU));
        assert_eq!((b.faces.len(), b.edges.len(), b.edges.iter().any(|e| e.rim.is_some())), (3, 2, false));
        // Round a part of the way it has the two ends, and nothing along the axis.
        let b = Brep::of(&round(&can, PI / 2.0));
        assert_eq!((b.faces.len(), b.edges.len()), (3, 8));
        close(b.area, 5.0 * PI);
    }

    #[test]
    fn a_cup_and_a_bent_strip_are_turned_as_in_fusion() {
        let b = Brep::of(&round(&lines(&[(0.0, 0.0), (2.0, 0.0), (2.0, 3.0)], false), TAU));
        close(b.area, 50.265_482_457_436_7);
        assert!(b.normal(0, V3::ZERO).dist(-V3::Z) < 1e-12 && b.normal(1, v3(0.0, 2.0, 1.5)).dist(V3::Y) < 1e-12);
        let mut rims: Vec<_> = b.edges.iter().map(|e| (e.points[0].z.round(), e.rim.is_some(), e.kind())).collect();
        rims.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(rims, [(0.0, false, "Circle3D"), (3.0, true, "Circle3D")]);
        let b = Brep::of(&round(&lines(&[(1.0, 2.0), (1.0, 0.0), (3.0, 0.0)], false), 200f64.to_radians()));
        close(b.area, 20.943_951_023_931_9);
        assert!(b.bounds.min.dist(v3(-3.0, -1.026_060_4, 0.0)) < 1e-6 && b.bounds.max.dist(v3(3.0, 3.0, 2.0)) < 1e-9);
        let (line, arc) = ("Line3D", "Arc3D");
        let (near, far) = ([-0.939_692_6, -0.342_020_1], [-2.819_077_9, -1.026_060_4]);
        has_edges(
            &b,
            &[
                (line, 1, [1.0, 0.0, 0.0], [1.0, 0.0, 2.0]),
                (arc, 1, [1.0, 0.0, 2.0], [near[0], near[1], 2.0]),
                (line, 1, [near[0], near[1], 0.0], [near[0], near[1], 2.0]),
                (arc, 2, [1.0, 0.0, 0.0], [near[0], near[1], 0.0]),
                (line, 1, [3.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
                (line, 1, [far[0], far[1], 0.0], [near[0], near[1], 0.0]),
                (arc, 1, [3.0, 0.0, 0.0], [far[0], far[1], 0.0]),
            ],
        );
    }

    #[test]
    fn what_is_in_one_line_is_one_face_and_what_is_apart_a_body() {
        let chain = lines(&[(0.0, 0.0), (2.0, 0.0), (5.0, 0.0), (5.0, 1.0)], false).joined();
        assert_eq!(chain.curves.iter().map(|(_, l)| &**l).collect::<Vec<_>>(), ["l0+l1", "l2"]);
        let round: Loop = (0..2)
            .map(|i| (Curve::Arc { c: V2::default(), r: 1.0, start: f64::from(i), sweep: 1.0 }, format!("a{i}").into()))
            .collect();
        let chain = Chain { curves: round, ends: Some(["first".into(), "last".into()]), turned: [false; 2] }.joined();
        assert!((chain.curves[0].0.len() - 2.0).abs() < 1e-12 && chain.curves.len() == 1);
        let chains = [lines(&[(0.0, 0.0), (2.0, 0.0)], false), lines(&[(0.0, 1.0), (2.0, 1.0)], false)];
        let both = strip(&mut Registry::default(), &Frame::WORLD, &chains, [0.0, 1.0], 0.0, &ends()).unwrap();
        let lumps = both.lumps();
        assert_eq!(lumps.iter().map(|s| (s.faces.len(), s.check().is_ok())).collect::<Vec<_>>(), [(1, true); 2]);
        assert!(crate::combine(&both, &both, crate::Op::Union).is_err());
        // In the mirror it looks to the other side, and its edges run along.
        let mirror = Frame { z: -V3::Z, ..Frame::WORLD };
        let (b, m) = (Brep::of(&lumps[0]), Brep::of(&lumps[0].moved(&mirror)));
        assert!(m.normal(0, V3::ZERO).dist(b.normal(0, V3::ZERO)) < 1e-12);
        assert_eq!(m.edges.iter().filter(|e| e.rim.is_some()).count(), 4);
    }
    #[test]
    fn what_is_behind_a_surface_is_as_far_as_what_is_before_it() {
        use crate::clearance::{Extent, Shape, nearest, tests::cuboid};
        let whole = |solid: &Solid| Shape::new(std::sync::Arc::new(Brep::of(solid)), Extent::Whole);
        let plate = whole(&straight(&lines(&[(0.0, 0.0), (4.0, 0.0)], false), 1.0, 0.0));
        for y in [5.0, -6.0] {
            let block = whole(&cuboid(v3(1.0, y, 0.0), v3(2.0, y + 1.0, 1.0)));
            close(nearest(&plate, &block, f64::INFINITY).unwrap().distance, 5.0);
        }
        let round = vec![(Curve::circle(v2(0.0, 0.0), 2.0), "c".into())];
        let tube = whole(&straight(&Chain { curves: round, ends: None, turned: [false; 2] }, 3.0, 0.0));
        let post = whole(&cuboid(v3(-0.5, -0.5, 1.0), v3(0.5, 0.5, 2.0)));
        close(nearest(&post, &tube, f64::INFINITY).unwrap().distance, 2.0 - 0.5_f64.sqrt());
    }

    #[test]
    fn a_line_on_the_axis_makes_nothing() {
        let line = lines(&[(0.0, 0.0), (0.0, 2.0)], false);
        let made = spin(&mut Registry::default(), &Frame::WORLD, &[line], 0.0, 1.0, &ends());
        assert!(matches!(made, Err(KernelError::Impossible(_))));
    }
}
