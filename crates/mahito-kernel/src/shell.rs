//! Hollowing a solid out, by moving its faces and taking the smaller solid away.

use crate::boolean::{Op, combine, untangle};
use crate::brep::Brep;
use crate::math::V3;
use crate::solid::{KernelError, Pool, Result, Solid};
use crate::surface::{Surface, settle};

/// The solid with its faces moved by `by(face)` along their outward normals, corners kept sharp.
/// Works while no face vanishes; when one would, that is an error.
pub fn offset(brep: &Brep, by: impl Fn(usize) -> f64) -> Result<Solid> {
    let solid = &brep.solid;
    let mut moved: Vec<Surface> = Vec::with_capacity(brep.faces.len());
    let gone = || KernelError::Impossible("That thickness is more than a rounded face has radius for.".to_owned());
    let mut face_of = vec![0usize; solid.facets.len()];
    for (f, face) in brep.faces.iter().enumerate() {
        let record = &solid.faces[face.source as usize];
        let d = if record.flip { -by(f) } else { by(f) };
        moved.push(record.surface.offset(d).ok_or_else(gone)?);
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
    let points: Vec<V3> = solid
        .points
        .iter()
        .zip(&at)
        .map(|(&p, faces)| settle(p, &faces.iter().map(|&f| moved[f]).collect::<Vec<_>>()))
        .collect();
    for (p, faces) in points.iter().zip(&at) {
        if faces.iter().any(|&f| moved[f].dist(*p).abs() > 1e-7) {
            return Err(KernelError::Unsupported("Hollowing out a solid with a corner this complex".into()));
        }
    }
    let mut out = Solid { points: Vec::new(), facets: Vec::new(), faces: Vec::new() };
    let mut pool = Pool::default();
    for (f, face) in brep.faces.iter().enumerate() {
        let mut record = solid.faces[face.source as usize].clone();
        record.surface = moved[f];
        record.label = format!("{}:inner", record.label).into();
        out.faces.push(record);
    }
    let folded =
        || KernelError::Unsupported("Hollowing out a solid that is thinner somewhere than its walls would be".into());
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
                KernelError::Unsupported("Hollowing out a solid whose rounded face would get narrower".into())
            });
        }
        let flat = crate::surface::Flat::through(pool.points[ids[0][0] as usize], n);
        if ids.iter().flatten().all(|&v| flat.dist(pool.points[v as usize]).abs() < 1e-8) {
            out.facets.push(crate::solid::Facet { flat, loops: ids, face: face_of[i] as u32 });
        } else if ids.len() == 1 {
            crate::build::push_facet(&mut out.facets, &pool, ids[0].clone(), face_of[i] as u32);
        } else {
            return Err(KernelError::Unsupported("Hollowing out a curved face with a hole in it".into()));
        }
    }
    out.points = pool.points;
    out.check()?;
    let out = untangle(out)?;
    if out.facet_volume() <= 0.0 {
        return Err(folded());
    }
    Ok(out)
}

/// Hollows a solid to walls `thickness` thick, open where the `open` faces were.
pub fn shell(brep: &Brep, open: &[usize], thickness: f64) -> Result<Solid> {
    if thickness <= 0.0 {
        return Err(KernelError::Impossible("A wall needs a thickness above zero.".into()));
    }
    let inner = offset(brep, |f| if open.contains(&f) { 0.0 } else { -thickness })?;
    combine(&brep.solid, &inner, Op::Difference)
}
