//! Faces cut in two along a tool, on a solid that stays whole.

use std::collections::BTreeMap;

use crate::boolean::{Op, combine};
use crate::brep::Brep;
use crate::math::V3;
use crate::solid::{Face, KernelError, Result, Solid};
use crate::surface::Surface;

/// Cuts these boundary faces along one surface of a tool, the only one that reaches them. Of each, what is outside the
/// tool and what is inside become faces of their own, and the edge between them has the outside on its left. None if
/// the tool divides none of them.
/// `begins` says where an edge that closes begins in Fusion, if that is known.
pub fn divide(
    brep: &Brep,
    faces: &[usize],
    tool: &Solid,
    along: &Surface,
    begins: impl Fn(usize) -> Option<V3>,
) -> Result<Option<Solid>> {
    if faces.iter().any(|&f| brep.surface(f).is_free_or_oval()) {
        return Err(KernelError::Unsupported("Dividing a free-form or an elliptical face".into()));
    }
    // Every boundary face is told by its number, to know it again in the two parts.
    let mut whole = brep.solid.clone();
    let source = |n: usize| &brep.solid.faces[brep.faces[n].source as usize];
    whole.faces = (0..brep.faces.len()).map(|n| Face { label: n.to_string().into(), ..source(n).clone() }).collect();
    for (n, face) in brep.faces.iter().enumerate() {
        face.facets.iter().for_each(|i| whole.facets[*i as usize].face = n as u32);
    }
    let inside = combine(&whole, tool, Op::Intersection)?;
    let mut outside = combine(&whole, tool, Op::Difference)?;
    if inside.is_empty() || outside.is_empty() {
        return Ok(None);
    }
    for face in &mut outside.faces {
        face.label = format!("{} out", face.label).into();
    }
    let mut out = combine(&outside, &inside, Op::Attach)?;
    // Which face each facet is of, and on which side of the border.
    let lost = || KernelError::Broken("The two sides of a cut do not fit on each other.".into());
    let told = |label: &str| {
        let (n, rest) = label.split_once(' ').unwrap_or((label, ""));
        Some((n.parse::<usize>().ok()?, rest.is_empty()))
    };
    let of: Option<Vec<(usize, bool)>> = out.facets.iter().map(|f| told(&out.faces[f.face as usize].label)).collect();
    let of = of.ok_or_else(lost)?;
    let is_cut = |n: usize| [false, true].iter().all(|inside| of.contains(&(n, *inside)));
    let cut: Vec<usize> = (0..brep.faces.len()).filter(|n| faces.contains(n) && is_cut(*n)).collect();
    if cut.is_empty() {
        return Ok(None);
    }
    out.faces = brep.solid.faces.clone();
    let mut halves = BTreeMap::new();
    for n in cut {
        for inside in [false, true] {
            halves.insert((n, inside), out.faces.len() as u32);
            let mut half = source(n).clone();
            half.cuts.push(along.clone());
            out.faces.push(half);
        }
    }
    // Where a closed edge began it still ends when it is divided, as in Fusion.
    for (e, edge) in brep.edges.iter().enumerate().filter(|(_, edge)| edge.closed()) {
        let side = |p: &V3| (*p - along.project(*p)).dot(along.normal(*p));
        let both = [-1.0, 1.0].map(|way| edge.points.iter().any(|p| side(p) * way > 1e-6));
        if both != [true; 2] || !edge.faces.iter().any(|n| halves.contains_key(&(*n as usize, true))) {
            continue;
        }
        let start = begins(e).filter(|start| edge.points.iter().any(|p| p.dist(*start) < 1e-7)).ok_or_else(|| {
            KernelError::Unsupported("Dividing a face with a round edge, of which nobody knows where it begins,".into())
        })?;
        if side(&start).abs() > 1e-6 {
            for n in edge.faces.map(|f| f as usize) {
                let parts = [false, true].map(|inside| halves.get(&(n, inside)).copied());
                let parts = parts.into_iter().map(|part| part.unwrap_or(brep.faces[n].source) as usize);
                parts.for_each(|part| out.faces[part].halves.push(start));
            }
        }
    }
    let mut facets: Vec<_> = of.into_iter().zip(out.facets).collect();
    for ((n, inside), facet) in &mut facets {
        facet.face = halves.get(&(*n, *inside)).copied().unwrap_or(brep.faces[*n].source);
        *inside &= halves.contains_key(&(*n, true));
    }
    // Of two faces that rank the same the first is on the left of an edge. So they stay in their order.
    facets.sort_by_key(|(of, _)| *of);
    out.facets = facets.into_iter().map(|(_, facet)| facet).collect();
    let out = out.dissolve();
    out.check()?;
    Ok(Some(out))
}
