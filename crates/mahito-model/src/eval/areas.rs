//! Flat faces as profiles: what of a face a feature is made from, and one outline for those that touch.

use mahito_kernel::build::{Curve, profile_contains};
use mahito_kernel::curves::Drawn;
use mahito_kernel::{Brep, Frame, Label, Loop, Profile, UNKNOWN, V2, V3};

use super::{ModelError, Result, Work, project, sketch_frame};
use crate::doc::{Area, PlaneRef, ProfileRef};
use crate::place::plane_of;
use crate::sketch::{Shape, Sketch};

impl Work<'_> {
    /// The profiles and faces a feature is made from, by the plane they are in, with the way y points in a sketch
    /// there, see `Face::up`. All their normals are the same.
    pub(super) fn areas(
        &self,
        profiles: &mut Vec<ProfileRef>,
        faces: &mut [Area],
    ) -> Result<Vec<(Frame, V3, Vec<Profile>)>> {
        let mut planes = Vec::new();
        if !profiles.is_empty() || faces.is_empty() {
            let (plane, profiles) = self.profiles(profiles)?;
            planes.push((plane, plane.y, profiles));
        }
        let mut touched = vec![false; planes.len()];
        for area in faces {
            let (plane, y, profile) = self.area(area)?;
            let there = planes
                .iter()
                .position(|(p, ..): &(Frame, _, _)| p.z.dist(plane.z) < 1e-7 && (plane.o - p.o).dot(p.z).abs() < 1e-6);
            match there {
                Some(i) => {
                    let onto = planes[i].0;
                    planes[i].2.push(profile.mapped(|p| onto.flat(plane.at(p)), false));
                    if planes[i].1.dist(y) > 1e-9 {
                        planes[i].1 = UNKNOWN;
                    }
                    touched[i] = true;
                }
                // With normals that differ, which one counts depends on the order in a way nobody knows.
                None if planes.first().is_some_and(|(p, ..)| p.z.dist(plane.z) > 1e-7) => {
                    return Err(ModelError::needs_fusion(
                        "One feature from faces or profiles that look different ways",
                    ));
                }
                None => {
                    planes.push((plane, y, vec![profile]));
                    touched.push(false);
                }
            }
        }
        for ((.., profiles), _) in planes.iter_mut().zip(touched).filter(|(_, touched)| *touched) {
            *profiles = together(profiles)?;
        }
        Ok(planes)
    }

    /// A face as a profile in its own plane. The curves go by the faces across them.
    fn area(&self, area: &mut Area) -> Result<(Frame, V3, Profile)> {
        let (body, f) = self.face(&mut area.face)?;
        let brep = body.brep();
        if !brep.surface(f).is_plane() {
            return Err(ModelError::model("A face that is not flat cannot be a profile."));
        }
        let at = brep.faces[f].inside;
        let plane = sketch_frame(at, brep.normal(f, at));
        let known = self.model.doc.knows_sketches_on(brep.label(f));
        let y = plane_of(brep, f).ok().filter(|_| known).map_or(UNKNOWN, |on| on.y);
        let round = across(brep, f);
        if area.round.is_empty() {
            area.round = round;
        } else if area.round != round {
            // Fusion goes on with the outline it had, which is no longer anywhere.
            return Err(ModelError::needs_fusion("A feature from a face whose outline an earlier feature has changed"));
        }
        let mut loops = Vec::new();
        for l in &brep.faces[f].loops {
            let mut curves = Loop::<Curve>::new();
            for (e, forward) in l {
                let edge = &brep.edges[*e as usize];
                let Some(Drawn::Plain(curve)) = project(&plane, brep, *e as usize) else {
                    let why = "A face with an edge that is not a line or an arc, as a profile,";
                    return Err(ModelError::needs_fusion(why));
                };
                let starts = plane.flat(if *forward { edge.points[0] } else { edge.points[edge.points.len() - 1] });
                let curve =
                    if curve.at(0.0).dist(starts) > curve.at(1.0).dist(starts) { curve.reversed() } else { curve };
                curves.push((curve, beyond(brep, f, *e).as_str().into()));
            }
            loops.push(curves);
        }
        Ok((plane, y, Profile::new(loops)))
    }
}

/// The name of the face on the other side of an edge.
fn beyond(brep: &Brep, f: usize, e: u32) -> String {
    let [a, b] = brep.edges[e as usize].faces;
    brep.label(if a as usize == f { b } else { a } as usize).to_string()
}

fn across(brep: &Brep, f: usize) -> Vec<String> {
    let mut out: Vec<String> = brep.faces[f].loops.iter().flatten().map(|(e, _)| beyond(brep, f, *e)).collect();
    out.sort_unstable();
    out
}

/// Makes one outline of areas in a plane that touch or overlap.
pub(super) fn together(areas: &[Profile]) -> Result<Vec<Profile>> {
    let Some(loops) = areas.iter().map(Profile::plain).collect::<Option<Vec<_>>>() else {
        return Err(ModelError::needs_fusion("One outline of several areas with an ellipse or a spline round them"));
    };
    let whole = picked(loops.iter().flatten().flatten(), |p| areas.iter().any(|area| profile_contains(area, p)))?;
    Ok(whole.into_iter().map(Profile::of).collect())
}

/// Of all that these curves part a plane into, what `keep` says yes to for a point in it. What touches is one
/// area, and where two of its sides are in line they are one.
pub(super) fn picked<'a>(
    curves: impl Iterator<Item = &'a (Curve, Label)>,
    keep: impl Fn(V2) -> bool,
) -> Result<Vec<Vec<Loop<Curve>>>> {
    let mut drawing = Sketch::new(PlaneRef::Origin("XY".into()));
    let mut names = Vec::new();
    for (curve, label) in curves {
        let curve = if matches!(curve, Curve::Arc { sweep, .. } if *sweep < 0.0) { curve.reversed() } else { *curve };
        let shape = match curve {
            Curve::Line { a, b } => Shape::Line { start: drawing.add_point(a), end: drawing.add_point(b) },
            Curve::Arc { c, r, .. } if curve.is_circle() => Shape::Circle { centre: drawing.add_point(c), radius: r },
            Curve::Arc { c, .. } => Shape::Arc {
                centre: drawing.add_point(c),
                start: drawing.add_point(curve.at(0.0)),
                end: drawing.add_point(curve.at(1.0)),
            },
        };
        names.push((drawing.add_curve(shape), label.to_string()));
    }
    let label = |id: &str| names.iter().find(|(curve, _)| curve == id).map_or_else(String::new, |(_, l)| l.clone());
    let mut pieces = drawing.profiles(label)?;
    pieces.retain(|piece| keep(piece.inside));
    let whole = drawing.together(&pieces, label)?.into_iter();
    let plain = whole.filter_map(|f| f.profile.plain());
    Ok(plain.map(|loops| loops.into_iter().map(straightened).collect()).collect())
}

fn straightened(curves: Loop<Curve>) -> Loop<Curve> {
    let mut out: Loop<Curve> = Vec::new();
    for (curve, label) in curves {
        match out.last_mut().and_then(|(last, _)| Some((on(last, &curve)?, last))) {
            Some((both, last)) => *last = both,
            None => out.push((curve, label)),
        }
    }
    if out.len() > 2
        && let Some(both) = on(&out[out.len() - 1].0, &out[0].0)
    {
        out[0].0 = both;
        out.pop();
    }
    out
}

/// Two curves in a row as one, if the second goes on as the first does.
fn on(a: &Curve, b: &Curve) -> Option<Curve> {
    let near = |p: V2, q: V2| p.dist(q) < 1e-6;
    match (*a, *b) {
        (Curve::Line { a, b }, Curve::Line { a: c, b: d }) => {
            let way = (b - a).unit();
            (near(b, c) && way.cross(d - a).abs() < 1e-7 && way.dot(d - c) > 0.0).then_some(Curve::Line { a, b: d })
        }
        (Curve::Arc { c, r, start, sweep }, Curve::Arc { c: e, r: s, sweep: more, .. }) => {
            let same = near(c, e) && (r - s).abs() < 1e-7 && near(a.at(1.0), b.at(0.0)) && sweep * more > 0.0;
            same.then_some(Curve::Arc { c, r, start, sweep: sweep + more })
        }
        _ => None,
    }
}
