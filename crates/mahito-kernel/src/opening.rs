//! Walls that lean, where some that lie on one another at first come apart on the way.

use crate::build::{Curve, Ends, Loop, Profile, ranked, side};
use crate::math::{Frame, V2, V3, WELD, v2, v3};
use crate::solid::{Face, Facet, FxMap, KernelError, Pool, Result, Solid, edge_key, edges_of};
use crate::surface::{Flat, Surface};

/// What a leaning outline of lines bounds from one height to another, with the same sides all the way.
#[derive(Clone, Debug)]
pub struct Slab {
    pub from: f64,
    pub to: f64,
    /// As it is halfway up.
    pub areas: Vec<Profile>,
}

impl Slab {
    /// A loop at both of its heights.
    fn ends(&self, curves: &Loop<Curve>, slope: f64) -> Result<Vec<[V2; 2]>> {
        let lines = curves.iter().map(|(curve, _)| match curve {
            Curve::Line { a, b } => Ok((*a, (*b - *a).unit())),
            Curve::Arc { .. } => Err(KernelError::Unsupported("Round walls that come apart as they lean".into())),
        });
        let lines = lines.collect::<Result<Vec<_>>>()?;
        let half = (self.to - self.from) * 0.5 * slope;
        let corner = |i: usize| {
            let ((_, u), (at, v)) = (lines[(i + lines.len() - 1) % lines.len()], lines[i]);
            // How it goes while each line goes out by one.
            let turn = u.cross(v);
            let way = if turn.abs() < 1e-9 { v2(v.y, -v.x) } else { (u - v) * (1.0 / turn) };
            [at - way * half, at + way * half]
        };
        Ok((0..lines.len()).map(corner).collect())
    }
}

/// Whether two faces lie in one plane and look the same way.
fn level(a: &Face, b: &Face) -> bool {
    match (&a.surface, &b.surface) {
        (Surface::Plane { o, n }, Surface::Plane { o: p, n: m }) => n.dist(*m) < 1e-9 && (*p - *o).dot(*n).abs() < WELD,
        _ => false,
    }
}

/// The solid of slabs that lie on one another, the lowest first.
pub fn opening(plane: &Frame, slabs: &[Slab], slope: f64, ends: &Ends) -> Result<Solid> {
    let (Some(first), Some(last)) = (slabs.first(), slabs.last()) else {
        return Err(KernelError::Impossible("The extrusion has no height.".into()));
    };
    let mut pool = Pool::default();
    let mut faces: Vec<Face> = Vec::new();
    let mut walls = Vec::new();
    let mut caps = [Vec::new(), Vec::new()];
    for (i, slab) in slabs.iter().enumerate() {
        let areas = slab.areas.iter().map(|area| area.plain_for("Leaning walls along")).collect::<Result<Vec<_>>>()?;
        for curves in areas.iter().flatten() {
            let corners = slab.ends(curves, slope)?;
            let mut at = |k: usize, z: f64| -> Vec<u32> {
                corners.iter().map(|c| pool.add(plane.at(c[k]) + plane.z * z)).collect()
            };
            let (low, high) = (at(0, slab.from), at(1, slab.to));
            for (k, (curve, label)) in curves.iter().enumerate() {
                let (Curve::Line { a, b }, next) = (curve, (k + 1) % curves.len()) else { continue };
                let d = (*b - *a).unit();
                let n = plane.dir(v3(d.y, -d.x, -slope)).unit();
                let o = plane.at(corners[k][0]) + plane.z * slab.from;
                let new = Face { surface: Surface::Plane { o, n }, ..side(plane, curve, label) };
                let same = |f: &Face| f.label == new.label && level(f, &new);
                let face = faces.iter().position(same).unwrap_or_else(|| {
                    faces.push(new);
                    faces.len() - 1
                });
                walls.push((vec![low[k], low[next], high[next], high[k]], face));
            }
            if i == 0 {
                caps[0].push(low.iter().rev().copied().collect::<Vec<_>>());
            }
            if i + 1 == slabs.len() {
                caps[1].push(high);
            }
        }
    }
    let count = faces.len();
    for (z, label, out) in [(first.from, &ends.start, -1.0), (last.to, &ends.end, 1.0)] {
        let surface = Surface::Plane { o: plane.o + plane.z * z, n: plane.z * out };
        faces.push(Face::new(surface, false, label.clone()));
    }
    // A corner of one wall can be in the middle of an edge of another.
    let through = |points: &[u32]| {
        let mut out: Vec<u32> = Vec::new();
        for (i, &a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            let (p, q) = (pool.points[a as usize], pool.points[b as usize]);
            let (way, len) = ((q - p).unit(), p.dist(q));
            if a == b {
                continue;
            }
            let on = |v: &V3| (WELD..len - WELD).contains(&(*v - p).dot(way)) && (*v - p).cross(way).len() < WELD;
            let mut between: Vec<(f64, u32)> = Vec::new();
            for (v, point) in pool.points.iter().enumerate().filter(|(v, _)| *v as u32 != a && *v as u32 != b) {
                if on(point) {
                    between.push(((*point - p).dot(way), v as u32));
                }
            }
            between.sort_by(|a, b| a.0.total_cmp(&b.0));
            out.push(a);
            out.extend(between.into_iter().map(|(_, v)| v));
        }
        out
    };
    let flat = |face: usize| match faces[face].surface {
        Surface::Plane { o, n } => Flat::through(o, n),
        _ => unreachable!("all of its faces are flat"),
    };
    let mut facets: Vec<Facet> = walls
        .iter()
        .map(|(points, face)| Facet::new(flat(*face), vec![through(points)], *face as u32))
        .filter(|facet| facet.loops[0].len() > 2)
        .collect();
    for (i, loops) in caps.iter().enumerate() {
        let loops = loops.iter().map(|points| through(points)).collect();
        facets.push(Facet::new(flat(count + i), loops, (count + i) as u32));
    }
    // What comes apart on the way was one wall below.
    let mut beside: FxMap<(u32, u32), usize> = FxMap::default();
    for i in 0..facets.len() {
        for (a, b) in edges_of(&facets[i].loops).collect::<Vec<_>>() {
            let Some(other) = beside.insert(edge_key(a, b), i) else { continue };
            let (p, q) = (facets[i].face, facets[other].face);
            if p != q && level(&faces[p as usize], &faces[q as usize]) {
                facets.iter_mut().filter(|f| f.face == p.max(q)).for_each(|f| f.face = p.min(q));
            }
        }
    }
    let solid = Solid { points: pool.points, facets, faces: ranked(faces, count, ends, plane.z) }.dissolve();
    solid.check()?;
    Ok(solid)
}
