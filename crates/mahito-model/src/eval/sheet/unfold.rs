//! Unfold and refold: bends rolled out into the plane of a sheet, and bent again with what was made there.

use std::f64::consts::TAU;

use mahito_kernel::Keep;
use mahito_kernel::{Brep, Curve, Ends, Frame, Label, Op, Profile, Registry, Solid, V2, Ways, prism, v2, v3};

use super::bends::{NEAR, sector};
use super::{Arc, Body, EdgeCurve, Job, Lump, Model, ModelError, Result, Surface, V3, Way, Work, made_by};
use crate::doc::What;
use crate::sheet::{Hem, HemShape, Refold, Sheet, Unfold};

/// How far beside a border a point is that tells what is there.
pub(super) const BESIDE: f64 = 1e-4;

/// What an unfold leaves for the refold that belongs to it.
#[derive(Clone, Debug)]
pub(crate) struct Unrolled {
    pub body: String,
    /// The body as it was.
    pub folded: Arc<Solid>,
    /// The names of the bends that were rolled out.
    pub bends: Vec<String>,
    /// A place in the sheet that stays where it is.
    pub still: V3,
    /// Where in the thickness a bend keeps its length.
    pub k: f64,
}

/// A bend that can be rolled out. `frame` has z along its axis and x to where it begins.
pub(super) struct Bend {
    frame: Frame,
    pub(super) radii: [f64; 2],
    pub(super) angle: f64,
    /// The border of its outer side: the angle and how far along the axis, with the name of the face beyond.
    pub(super) outline: Vec<Border>,
    /// The names of its two sides.
    inner: Label,
    outer: Label,
    /// How long a radian of it is in the flat.
    pub(super) flat: f64,
}

pub(super) type Border = Vec<(V2, Label)>;

/// A sheet between bends, or a bend: folded, flat and how it gets from the one to the other.
pub(super) struct Part {
    folded: Arc<Solid>,
    pub(super) flat: Arc<Solid>,
    pub(super) to_flat: Frame,
    pub(super) bend: Option<Bend>,
}

/// The bend that a face belongs to: its name, without that of the side.
pub(super) fn bend_of(label: &str) -> Option<String> {
    let at = label.find(":bend.").or_else(|| label.find(":arc."))?;
    let side = at + 1 + label[at + 1..].find(':')?;
    let end = label[side..].find('#').map_or(label.len(), |i| side + i);
    Some(format!("{}{}", &label[..side], &label[end..]))
}

fn across(brep: &Brep, edge: u32, face: usize) -> usize {
    let [a, b] = brep.edges[edge as usize].faces;
    if a as usize == face { b as usize } else { a as usize }
}

/// The corners of the borders of a face, in a plane, with the name of what is beyond the line from each to the
/// next. All lines have to go along one of the two axes, and None if they do not.
fn borders(brep: &Brep, face: usize, flat: &dyn Fn(V3) -> V2) -> Option<Vec<Border>> {
    let square = |a: V2, b: V2| (a.x - b.x).abs() < NEAR || (a.y - b.y).abs() < NEAR;
    let mut out = Vec::new();
    for border in &brep.faces[face].loops {
        let mut corners: Border = Vec::new();
        for &(e, forwards) in border {
            let edge = &brep.edges[e as usize];
            let ends = edge.vertices.map(|v| flat(brep.vertices[v as usize]));
            let [from, to] = if forwards { ends } else { [ends[1], ends[0]] };
            if edge.closed() || matches!(edge.curve, EdgeCurve::Free | EdgeCurve::Ellipse { .. }) || !square(from, to) {
                return None;
            }
            corners.push((from, brep.label(across(brep, e, face)).clone()));
        }
        out.push(corners);
    }
    Some(out)
}

/// The area within borders, less that of the holes.
fn area(borders: &[Border]) -> f64 {
    let one = |b: &Border| (0..b.len()).map(|i| 0.5 * b[i].0.cross(b[(i + 1) % b.len()].0)).sum::<f64>();
    borders.iter().map(one).sum::<f64>().abs()
}

/// Whether a place is within borders.
fn within(borders: &[Border], p: V2) -> bool {
    let sides = borders.iter().flat_map(|b| (0..b.len()).map(|i| (b[i].0, b[(i + 1) % b.len()].0)));
    let crossed = |(a, b): &(V2, V2)| (a.y > p.y) != (b.y > p.y) && a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) > p.x;
    sides.filter(crossed).count() % 2 == 1
}

/// The names of the bends of a body, in the order their faces come in.
pub(super) fn names(brep: &Brep) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in (0..brep.faces.len()).filter(|&f| matches!(brep.surface(f), Surface::Cylinder { .. })) {
        if let Some(name) = bend_of(brep.label(f)).filter(|name| !out.contains(name)) {
            out.push(name);
        }
    }
    out
}

/// The round faces of each bend: those on its inner side, and those on its outer one.
pub fn bends(brep: &Brep) -> Vec<[Vec<usize>; 2]> {
    let round = |f: usize| if let Surface::Cylinder { r, .. } = *brep.surface(f) { Some(r) } else { None };
    let sides = |name: String| {
        let of = |f: &usize| bend_of(brep.label(*f)).as_ref() == Some(&name);
        let all: Vec<(usize, f64)> = (0..brep.faces.len()).filter(of).filter_map(|f| Some((f, round(f)?))).collect();
        let inner = all.iter().map(|(_, r)| *r).fold(f64::INFINITY, f64::min);
        let (inner, outer): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, r)| r - inner < NEAR);
        [inner, outer].map(|side| side.into_iter().map(|(f, _)| f).collect())
    };
    names(brep).into_iter().map(sides).collect()
}

impl Bend {
    fn of(brep: &Brep, name: &str, k: f64) -> Result<Bend> {
        let odd = |what: &str| Err(ModelError::needs_fusion(what));
        let round = |f: &usize| match *brep.surface(*f) {
            Surface::Cylinder { o, axis, r } if bend_of(brep.label(*f)).as_deref() == Some(name) => Some((o, axis, r)),
            _ => None,
        };
        let faces: Vec<usize> = (0..brep.faces.len()).filter(|f| round(f).is_some()).collect();
        let radii: Vec<f64> = faces.iter().filter_map(round).map(|(_, _, r)| r).collect();
        let inner = radii.iter().copied().fold(f64::INFINITY, f64::min);
        let outer = radii.iter().copied().fold(0.0, f64::max);
        let on = |r: f64| -> Vec<usize> {
            faces.iter().zip(&radii).filter(|(_, own)| (**own - r).abs() < NEAR).map(|(f, _)| *f).collect()
        };
        let (ins, outs) = (on(inner), on(outer));
        let Some((o, axis, _)) = outs.first().and_then(round) else { return odd("Unfolding a bend that is gone") };
        if outer - inner < NEAR || ins.len() + outs.len() != faces.len() {
            return odd("Unfolding a bend that has lost one of its sides");
        }

        // It begins after the widest gap round its axis.
        let around = Frame::from_normal(o, axis);
        let turn = |p: V3| around.flat(p).angle().rem_euclid(TAU);
        let mut spans: Vec<[f64; 2]> = Vec::new();
        for (e, _) in outs.iter().flat_map(|&f| brep.faces[f].loops.iter().flatten()) {
            let edge = &brep.edges[*e as usize];
            if let EdgeCurve::Circle { sweep, .. } = edge.curve {
                let ends = edge.vertices.map(|v| turn(brep.vertices[v as usize]));
                let from = if edge.heading().dot(axis.cross(edge.middle() - o)) > 0.0 { ends[0] } else { ends[1] };
                spans.push([from, from + sweep.abs()]);
            }
        }
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let Some(first) = spans.first().copied() else { return odd("Unfolding a bend without ends") };
        let (mut gap, mut start, mut end) = (0.0, first[0], first[1]);
        for &[from, to] in spans[1..].iter().chain([&[first[0] + TAU, first[1] + TAU]]) {
            if from - end > gap {
                (gap, start) = (from - end, from);
            }
            end = end.max(to);
        }
        let angle = TAU - gap;
        if gap < NEAR {
            return odd("Unfolding a bend that goes all the way round");
        }
        let x = around.x * start.cos() + around.y * start.sin();
        let frame = Frame { o, x, y: axis.cross(x), z: axis };
        let place = |p: V3| {
            let at = frame.flat(p).angle().rem_euclid(TAU);
            // What lies at the start can come out a little before it.
            v2(if at > angle + 0.5 * gap { at - TAU } else { at }, (p - o).dot(axis))
        };
        let mut outline = Vec::new();
        for &f in &outs {
            let Some(borders) = borders(brep, f, &place) else {
                return odd("Unfolding a bend with a round or slanted cut in it");
            };
            outline.extend(borders);
        }
        let covered = |faces: &[usize], r: f64| faces.iter().map(|&f| brep.faces[f].area).sum::<f64>() / r;
        if (covered(&ins, inner) - area(&outline)).abs() > NEAR || (covered(&outs, outer) - area(&outline)).abs() > NEAR
        {
            return odd("Unfolding a bend whose cuts do not go straight through");
        }
        Ok(Bend {
            frame,
            radii: [inner, outer],
            angle,
            outline,
            inner: brep.label(ins[0]).clone(),
            outer: brep.label(outs[0]).clone(),
            flat: inner + k * (outer - inner),
        })
    }

    /// A place in the middle of the thickness, by the angle and how far along the axis.
    fn at(&self, p: V2) -> V3 {
        let r = 0.5 * (self.radii[0] + self.radii[1]);
        self.frame.point(v3(r * p.x.cos(), r * p.x.sin(), p.y))
    }

    /// Where it lies rolled out from its start: x round it, y along the axis, z outwards from the inner side.
    pub(super) fn plan(&self) -> Frame {
        let Frame { o, x, y, z } = self.frame;
        Frame { o: o + x * self.radii[0], x: y, y: z, z: x }
    }

    /// How the sheet at its end gets to where it lies when the one at its start stays.
    fn rolls(&self) -> Frame {
        let Frame { o, y, z, .. } = self.frame;
        Frame::translation(y * (self.angle * self.flat)).then(&Frame::rotation(o, z, -self.angle))
    }

    /// The piece of the ring between two angles and two places along the axis, a little wider than the sheet.
    fn ring(&self, registry: &mut Registry, [from, to]: [V2; 2], names: [&Label; 4]) -> Result<Solid> {
        let [inner, outer] = self.radii;
        let room = 0.1 * inner.min(outer - inner);
        let [low, high, start, end] = names;
        let curves = sector(v2(0.0, 0.0), [inner - room, outer + room], from.x, to.x - from.x);
        let sides = [&self.outer, end, &self.inner, start];
        let profile = Profile::new(vec![curves.into_iter().zip(sides).map(|(c, name)| (c, name.clone())).collect()]);
        let ends = Ends {
            start: low.clone(),
            end: high.clone(),
            ranks: [-1, 1],
            ways: Ways::RANKS,
            up: V3::ZERO,
            unknown: [false; 3],
        };
        Ok(prism(registry, &self.frame, &profile, from.y, to.y, 0.0, &ends)?)
    }

    /// Itself rolled out, with the names its faces have.
    fn rolled(&self, registry: &mut Registry) -> Result<Solid> {
        let line = |b: &Border, i: usize| {
            let [a, b] = [i, i + 1].map(|i| b[i % b.len()].0).map(|p| v2(p.x * self.flat, p.y));
            Curve::Line { a, b }
        };
        let border = |b: &Border| (0..b.len()).map(|i| (line(b, i), b[i].1.clone())).collect();
        let ends = Ends {
            start: self.inner.clone(),
            end: self.outer.clone(),
            ranks: [-1, 1],
            ways: Ways::RANKS,
            up: V3::ZERO,
            unknown: [false; 3],
        };
        // A slot can have divided it. The borders of holes go round the other way.
        let turns = |b: &Border| (0..b.len()).map(|i| b[i].0.cross(b[(i + 1) % b.len()].0)).sum::<f64>();
        let largest = self.outline.iter().map(turns).fold(0.0, |m: f64, a| if a.abs() > m.abs() { a } else { m });
        let (pieces, holes): (Vec<_>, Vec<_>) = self.outline.iter().partition(|b| turns(b) * largest > 0.0);
        let mut out = Solid::default();
        for piece in pieces {
            let inside = holes.iter().copied().filter(|hole| within(std::slice::from_ref(piece), hole[0].0));
            let profile = Profile::new(std::iter::once(piece).chain(inside).map(border).collect());
            let height = self.radii[1] - self.radii[0];
            out = out.beside(&prism(registry, &self.plan(), &profile, 0.0, height, 0.0, &ends)?);
        }
        Ok(out)
    }
}

/// The place in the largest facet of a solid, a little inside.
fn inside(solid: &Solid) -> V3 {
    let mut best = (0.0, V3::ZERO);
    for (corners, _) in solid.triangles() {
        let [a, b, c] = corners.map(|i| solid.points[i as usize]);
        let n = (b - a).cross(c - a);
        if n.len() > best.0 {
            best = (n.len(), (a + b + c) * (1.0 / 3.0) - n.unit() * BESIDE);
        }
    }
    best.1
}

impl Model {
    /// Whether a flange that made faces of this also made faces of what was unfolded: that itself, or a copy of it.
    /// Nobody knows a rule for how Fusion lays things on those from then on, refolded or not.
    pub fn was_unfolded(&self, solid: &Solid) -> bool {
        let made = |feature: &str, solid: &Solid| solid.faces.iter().any(|face| made_by(feature, &face.label));
        let timeline = &self.doc.timeline;
        let unrolled = || timeline.iter().filter_map(|f| self.output(&f.id)?.unrolled.as_ref());
        let mut flanges = timeline.iter().filter(|f| matches!(f.what, What::Sheet(_)));
        flanges.any(|f| made(&f.id, solid) && unrolled().any(|flat| made(&f.id, &flat.folded)))
    }
}

impl Work<'_> {
    pub(super) fn unfold(&mut self, u: &mut Unfold) -> Result<()> {
        let (body, still) = self.face(&mut u.still)?;
        let brep = body.brep().clone();
        if !matches!(brep.surface(still), Surface::Plane { .. }) {
            return Err(ModelError::model("The face that stays where it is has to be flat."));
        }
        if self.model.doc.is_of_sheet(brep.label(still)) && !self.model.doc.is_side_of_sheet(brep.label(still)) {
            return Err(ModelError::model(
                "The face that stays where it is has to be a side of the sheet, not an edge.",
            ));
        }
        if let Some(open) = self.unrolled() {
            let why = if open == body.id {
                "Bends of this part are still unfolded."
            } else {
                "Another body of this component is still unfolded, and Fusion unfolds one at a time."
            };
            return Err(ModelError::model(why).way(Way::RefoldFirst));
        }
        let all = names(&brep);
        let bends = match &mut u.bends {
            None => all,
            Some(picked) => {
                let mut out = Vec::new();
                for r in picked {
                    let (on, f) = self.face(r)?;
                    let name = bend_of(brep.label(f)).filter(|name| on.id == body.id && all.contains(name));
                    let name =
                        name.ok_or_else(|| ModelError::model("What is unfolded has to be bends of the same body."))?;
                    if !out.contains(&name) {
                        out.push(name);
                    }
                }
                out
            }
        };
        if bends.is_empty() {
            return Err(ModelError::model("There is no bend to unfold."));
        }
        bends.iter().try_for_each(|name| self.can_unroll(name))?;
        let face = &brep.faces[still];
        let made = Unrolled {
            body: body.id.clone(),
            folded: body.solid.clone(),
            bends,
            still: face.inside - brep.normal(still, face.inside) * BESIDE,
            k: self.rule()?.k,
        };
        let parts = self.roll_out(&made)?;
        let flat: Vec<Arc<Solid>> = parts.into_iter().map(|part| part.flat).collect();
        let flat = self.put_on(flat[0].clone(), &flat[1..], false)?;
        self.replace(&body.id, vec![Lump::new(flat)]);
        self.step.output.unrolled = Some(made);
        Ok(())
    }

    /// The body of this component that an earlier unfold left flat, if it was not refolded yet.
    fn unrolled(&self) -> Option<&str> {
        let doc = &self.model.doc;
        let before = || doc.timeline.iter().take_while(|f| f.id != self.feature);
        let folded = |id: &str| {
            let again = |f: &crate::doc::Feature| matches!(&f.what, What::Sheet(Sheet::Refold(r)) if r.unfold == *id);
            before().any(|f| again(f) && !f.suppressed && self.model.issue(&f.id).is_none())
        };
        let mut own = before().filter(|f| f.component == self.component && !f.suppressed && !folded(&f.id));
        own.find_map(|f| Some(self.model.output(&f.id)?.unrolled.as_ref()?.body.as_str()))
    }

    /// Whether it is known what a bend becomes in the flat.
    pub(super) fn can_unroll(&self, name: &str) -> Result<()> {
        match name.split(':').next().and_then(|id| self.model.doc.feature(id)).map(|f| &f.what) {
            Some(What::Sheet(Sheet::Hem(Hem { shape: HemShape::Rope { .. } | HemShape::Double { .. }, .. }))) => {
                Err(ModelError::needs_fusion("Unfolding a rope or double hem"))
            }
            _ => Ok(()),
        }
    }

    /// The sheets and bends of a body, from the sheet that stays on, each after the one it goes on from.
    pub(super) fn roll_out(&mut self, made: &Unrolled) -> Result<Vec<Part>> {
        let brep = self.boundary(&made.folded);
        let bends = made.bends.iter().map(|name| Bend::of(&brep, name, made.k)).collect::<Result<Vec<_>>>()?;
        let nobody: Label = "".into();
        let (mut pieces, mut rest) = (Vec::new(), made.folded.clone());
        for bend in &bends {
            let places = || bend.outline.iter().flatten().map(|(p, _)| p.y);
            let ends = [places().fold(f64::INFINITY, f64::min), places().fold(f64::NEG_INFINITY, f64::max)];
            let reach = [v2(0.0, ends[0]), v2(bend.angle, ends[1])];
            let ring = Arc::new(bend.ring(&mut self.model.registry, reach, [&nobody; 4])?);
            let piece = self.made(Job::Combined(made.folded.clone(), ring.clone(), Op::Intersection))?.solid.clone();
            let [r, outer] = bend.radii;
            let volume = area(&bend.outline) * 0.5 * (outer * outer - r * r);
            if (Brep::of(&piece).volume - volume).abs() > NEAR * (1.0 + volume) {
                return Err(ModelError::needs_fusion("Unfolding a bend that has other sheet metal beside it"));
            }
            check_sides(bend, &made.folded)?;
            pieces.push(piece);
            rest = self.made(Job::Combined(rest, ring, Op::Difference))?.solid.clone();
        }
        let sheets: Vec<Arc<Solid>> = rest.lumps().into_iter().map(Arc::new).collect();
        // The sheets at the start and the end of each bend.
        let beside = |bend: &Bend, end: usize| -> Vec<usize> {
            let at = [0.0, bend.angle][end];
            let beyond = [-BESIDE, BESIDE][end];
            let borders = bend.outline.iter().flat_map(|b| (0..b.len()).map(|i| [b[i].0, b[(i + 1) % b.len()].0]));
            let there = borders.filter(|[a, b]| (a.x - at).abs() < NEAR && (b.x - at).abs() < NEAR);
            let y = bend.frame.y * at.cos() - bend.frame.x * at.sin();
            let mut out: Vec<usize> = there
                .filter_map(|[a, b]| {
                    let p = bend.at(v2(at, 0.5 * (a.y + b.y))) + y * beyond;
                    sheets.iter().position(|sheet| sheet.contains(p))
                })
                .collect();
            out.sort_unstable();
            out.dedup();
            out
        };
        let sides: Vec<[Vec<usize>; 2]> = bends.iter().map(|b| [beside(b, 0), beside(b, 1)]).collect();
        let first = sheets.iter().position(|sheet| sheet.contains(made.still));
        let first = first.ok_or_else(|| {
            ModelError::model("The face that stays where it is has to be beside the bends, and not in one.")
        })?;

        let mut places: Vec<Option<Frame>> = vec![None; sheets.len()];
        places[first] = Some(Frame::WORLD);
        let part = |i: usize, to_flat: Frame| Part {
            folded: sheets[i].clone(),
            flat: if i == first { sheets[i].clone() } else { Arc::new(sheets[i].moved(&to_flat)) },
            to_flat,
            bend: None,
        };
        let mut out = vec![part(first, Frame::WORLD)];
        let mut left: Vec<(Bend, Arc<Solid>, [Vec<usize>; 2])> =
            bends.into_iter().zip(pieces).zip(sides).map(|((bend, piece), sides)| (bend, piece, sides)).collect();
        while !left.is_empty() {
            let known = |sides: &[Vec<usize>; 2]| {
                (0..2).find_map(|end| sides[end].iter().find_map(|&i| Some((end, places[i]?))))
            };
            let Some((i, (end, place))) = left.iter().enumerate().find_map(|(i, l)| Some((i, known(&l.2)?))) else {
                return Err(ModelError::needs_fusion("Unfolding a sheet that hangs together beside its bends"));
            };
            let (bend, piece, sides) = left.remove(i);
            let rolls = bend.rolls();
            let start = if end == 0 { place } else { place.then(&rolls.inverse()) };
            let mut next = Vec::new();
            for (sheet, place) in
                sides.iter().zip([start, start.then(&rolls)]).flat_map(|(s, p)| s.iter().map(move |&i| (i, p)))
            {
                match places[sheet] {
                    None => {
                        places[sheet] = Some(place);
                        next.push(part(sheet, place));
                    }
                    Some(there) if there.near(&place, NEAR) => {}
                    Some(_) => return Err(ModelError::needs_fusion("Unfolding a sheet that closes round on itself")),
                }
            }
            let flat = Arc::new(bend.rolled(&mut self.model.registry)?.moved(&start));
            out.push(Part { folded: piece, flat, to_flat: start, bend: Some(bend) });
            out.extend(next);
        }
        if places.iter().any(Option::is_none) {
            return Err(ModelError::needs_fusion("Unfolding a sheet that hangs together beside its bends"));
        }
        Ok(out)
    }

    pub(super) fn refold(&mut self, r: &Refold) -> Result<()> {
        let doc = &self.model.doc;
        let lost = |why: &str| ModelError::new("LOST_REFERENCE", why.to_owned());
        let made = self.model.output(&r.unfold).and_then(|o| o.unrolled.clone());
        let made = made.ok_or_else(|| lost("What it bends again is no longer unfolded there."))?;
        let mine = |f: &crate::doc::Feature| matches!(&f.what, What::Sheet(Sheet::Refold(o)) if o.unfold == r.unfold);
        let (from, to) = (doc.position(&r.unfold).unwrap_or(0), doc.position(&self.feature).unwrap_or(0));
        if doc.timeline[from..to].iter().any(|f| mine(f) && !f.suppressed && self.model.issue(&f.id).is_none()) {
            return Err(ModelError::model("That unfold has been refolded already."));
        }
        let since = |by: &str| doc.position(by).is_some_and(|at| at > from && at < to);
        if doc.apart().any(|split| split.body == made.body && since(split.by) && split.pieces.len() > 1) {
            return Err(ModelError::needs_fusion("Refolding a sheet that was cut in two while it was flat"));
        }
        let body = self.step.bodies.iter().find(|b| b.id == made.body).cloned();
        let body: Arc<Body> = body.ok_or_else(|| lost("The body it bends again is no longer there."))?;

        let parts = self.roll_out(&made)?;
        let flats: Vec<Arc<Solid>> = parts.iter().map(|part| part.flat.clone()).collect();
        let flat = self.put_on(flats[0].clone(), &flats[1..], false)?;
        let folded = if body.solid.is_exactly(&flat) {
            made.folded.clone()
        } else {
            self.bend_again(&parts, &flat, &body.solid)?
        };
        self.replace(&body.id, vec![Lump::new(folded)]);
        Ok(())
    }

    /// Bends a sheet that something was cut out of while it lay flat.
    fn bend_again(&mut self, parts: &[Part], flat: &Arc<Solid>, now: &Arc<Solid>) -> Result<Arc<Solid>> {
        let more = self.made(Job::Combined(now.clone(), flat.clone(), Op::Difference))?.solid.facet_volume();
        if more > 1e-9 * (1.0 + flat.facet_volume()) {
            return Err(ModelError::needs_fusion("Refolding a sheet that was not only cut while it was flat"));
        }
        let mut rest = now.clone();
        for part in parts.iter().filter(|part| part.bend.is_some()) {
            rest = self.made(Job::Combined(rest, part.flat.clone(), Op::Difference))?.solid.clone();
        }
        let mut sheets: Vec<Vec<Arc<Solid>>> = vec![Vec::new(); parts.len()];
        for lump in rest.lumps() {
            let p = inside(&lump);
            let home = parts.iter().position(|part| part.bend.is_none() && part.flat.contains(p));
            let home = home.ok_or_else(|| ModelError::needs_fusion("Refolding what is left of this sheet"))?;
            sheets[home].push(Arc::new(lump.moved(&parts[home].to_flat.inverse())));
        }
        let mut pieces = Vec::new();
        for (part, own) in parts.iter().zip(sheets) {
            match &part.bend {
                None => pieces.extend(own),
                Some(bend) => pieces.extend(self.bend_piece(bend, part, now)?),
            }
        }
        let Some(first) = pieces.first().cloned() else {
            return Err(ModelError::model("There is nothing left of the sheet."));
        };
        self.put_on(first, &pieces[1..], false)
    }

    /// What is left of a bend. None if all of it is gone.
    fn bend_piece(&mut self, bend: &Bend, part: &Part, now: &Arc<Solid>) -> Result<Option<Arc<Solid>>> {
        let left = self.made(Job::Combined(now.clone(), part.flat.clone(), Op::Intersection))?.solid.clone();
        let whole = part.flat.facet_volume();
        if (left.facet_volume() - whole).abs() < 1e-9 * (1.0 + whole) {
            return Ok(Some(part.folded.clone()));
        }
        if left.is_empty() {
            return Ok(None);
        }
        let plan = part.to_flat.then(&bend.plan());
        let brep = Brep::of(&left);
        let odd = || ModelError::needs_fusion("Refolding a bend that has a round or slanted cut in it");
        // By how far out they are, as the cut can have taken the names along.
        let height = bend.radii[1] - bend.radii[0];
        let level = |f: &usize, h: f64| {
            let n = brep.normal(*f, brep.faces[*f].inside);
            n.dot(plan.z).abs() > 1.0 - 1e-9 && (plan.local(brep.faces[*f].inside).z - h).abs() < NEAR
        };
        let mut outline = Vec::new();
        let (mut top, mut bottom) = (0.0, 0.0);
        for f in 0..brep.faces.len() {
            if level(&f, height) {
                outline.extend(borders(&brep, f, &|p| plan.flat(p)).ok_or_else(odd)?);
                top += brep.faces[f].area;
            } else if level(&f, 0.0) {
                bottom += brep.faces[f].area;
            }
        }
        if (top - bottom).abs() > NEAR || (brep.volume - top * height).abs() > NEAR {
            return Err(odd());
        }
        let was: Vec<Border> = bend
            .outline
            .iter()
            .map(|b| b.iter().map(|(p, l)| (v2(p.x * bend.flat, p.y), l.clone())).collect())
            .collect();
        let mut piece = part.folded.clone();
        for ([from, to], names) in gone(&was, &outline) {
            let [from, to] = [from, to].map(|p| v2(p.x / bend.flat, p.y));
            let names = names.each_ref().map(|name| name.as_ref().unwrap_or(&bend.inner));
            let ring = Arc::new(bend.ring(&mut self.model.registry, [from, to], names)?);
            piece = self.made(Job::Combined(piece, ring, Op::Difference))?.solid.clone();
        }
        Ok(Some(piece))
    }
}

/// A bend may only hang together with the sheets at its two ends.
fn check_sides(bend: &Bend, body: &Solid) -> Result<()> {
    for border in &bend.outline {
        for (i, (a, _)) in border.iter().enumerate() {
            let b = border[(i + 1) % border.len()].0;
            let at_end = |x: f64| (a.x - x).abs() < NEAR && (b.x - x).abs() < NEAR;
            if at_end(0.0) || at_end(bend.angle) {
                continue;
            }
            let middle = (*a + b) * 0.5;
            let along = (b - *a).unit();
            let beside = |by: f64| body.contains(bend.at(middle + v2(-along.y, along.x) * by));
            if beside(BESIDE) && beside(-BESIDE) {
                return Err(ModelError::needs_fusion(
                    "Unfolding a bend that hangs together with sheet metal beside it",
                ));
            }
        }
    }
    Ok(())
}

type Names = [Option<Label>; 4];

/// The rectangles that borders have lost, each as large as it can be, with the names of what is now there at
/// its low, high, first and last side.
fn gone(was: &[Border], now: &[Border]) -> Vec<([V2; 2], Names)> {
    let corners = || was.iter().chain(now).flatten().map(|(p, _)| *p);
    let sorted = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() < NEAR);
        all
    };
    let (xs, ys) = (sorted(corners().map(|p| p.x).collect()), sorted(corners().map(|p| p.y).collect()));
    let lost = |i: usize, j: usize| {
        let p = v2(0.5 * (xs[i] + xs[i + 1]), 0.5 * (ys[j] + ys[j + 1]));
        within(was, p) && !within(now, p)
    };
    let (m, n) = (xs.len().saturating_sub(1), ys.len().saturating_sub(1));
    let mut done = vec![vec![false; n]; m];
    let mut out = Vec::new();
    for i in 0..m {
        for j in 0..n {
            if done[i][j] || !lost(i, j) {
                continue;
            }
            let (mut a, mut b, mut c, mut d) = (i, i + 1, j, j + 1);
            let row = |a: usize, b: usize, j: usize| (a..b).all(|i| lost(i, j));
            let column = |i: usize, c: usize, d: usize| (c..d).all(|j| lost(i, j));
            while a > 0 && column(a - 1, c, d) {
                a -= 1
            }
            while b < m && column(b, c, d) {
                b += 1
            }
            while c > 0 && row(a, b, c - 1) {
                c -= 1
            }
            while d < n && row(a, b, d) {
                d += 1
            }
            (a..b).for_each(|i| (c..d).for_each(|j| done[i][j] = true));
            let (from, to) = (v2(xs[a], ys[c]), v2(xs[b], ys[d]));
            // The name along a side, by the longest border that lies on it.
            let name = |on: &dyn Fn(V2) -> f64, along: &dyn Fn(V2) -> f64, low: f64, high: f64| {
                let sides = now.iter().flat_map(|b| (0..b.len()).map(|i| (b[i].0, b[(i + 1) % b.len()].0, &b[i].1)));
                let shared =
                    sides.filter(|(p, q, _)| on(*p).abs() < NEAR && on(*q).abs() < NEAR).map(|(p, q, name)| {
                        let (p, q) = (along(p).min(along(q)), along(p).max(along(q)));
                        (q.min(high) - p.max(low), name)
                    });
                shared.filter(|(l, _)| *l > NEAR).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, name)| name.clone())
            };
            let names = [
                name(&|p| p.y - from.y, &|p| p.x, from.x, to.x),
                name(&|p| p.y - to.y, &|p| p.x, from.x, to.x),
                name(&|p| p.x - from.x, &|p| p.y, from.y, to.y),
                name(&|p| p.x - to.x, &|p| p.y, from.y, to.y),
            ];
            out.push(([from, to], names));
        }
    }
    out
}
