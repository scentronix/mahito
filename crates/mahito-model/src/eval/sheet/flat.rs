//! The flat pattern of a sheet metal body: all of it rolled out as one sheet, with a line in the middle of every bend.

use mahito_kernel::{Brep, EdgeCurve, Frame, Op, V2, v2};

use super::bends::NEAR;
use super::unfold::{BESIDE, Part, Unrolled, bend_of, names};
use super::{Arc, Job, Length, Model, ModelError, Result, Solid, Surface, V3, Way, Work};

/// It lies as in Fusion: the side that was picked looks up at z = 0, and the longest straight edge goes along x
/// from the origin with the sheet to its left.
#[derive(Clone, Debug)]
pub struct FlatPattern {
    pub solid: Arc<Solid>,
    /// The other side of the sheet is this far below.
    pub thickness: f64,
    pub bends: Vec<BendLine>,
}

/// Where a bend is made in the flat sheet.
#[derive(Clone, Debug)]
pub struct BendLine {
    /// Its pieces, more than one where a slot goes through it.
    pub lines: Vec<[V2; 2]>,
    /// Whether it bends towards the side that looks up.
    pub up: bool,
    pub angle: f64,
    pub radius: f64,
}

impl Model {
    /// The flat pattern of a body with one of its flat faces looking up. `along` is what x keeps to where two of
    /// the edges are as long.
    pub fn flat_pattern(&mut self, body: &str, up: usize, along: V3) -> Result<FlatPattern> {
        let there = self.body(body).cloned();
        let there = there.ok_or_else(|| ModelError::model("There is no such body to flatten."))?;
        let mut work = self.work(&there.component);
        let made = work.flatten(&there.solid, &there.brep().clone(), up, along);
        made.map_err(|e| if e.code == "NEEDS_FUSION" { e.way(Way::PlainSheet) } else { e })
    }
}

impl Work<'_> {
    fn flatten(&mut self, solid: &Arc<Solid>, brep: &Brep, up: usize, along: V3) -> Result<FlatPattern> {
        if !matches!(brep.surface(up), Surface::Plane { .. }) {
            return Err(ModelError::model("The side of a flat pattern that looks up has to be a flat face."));
        }
        let doc = &self.model.doc;
        let rolled_out = |f: usize| {
            let label = brep.label(f);
            brep.surface(f).is_plane() && doc.is_side_of_sheet(label) && bend_of(label).is_some()
        };
        if (0..brep.faces.len()).any(rolled_out) {
            return Err(ModelError::model("A bend of this part is still unfolded.").way(Way::RefoldFirst));
        }
        let bends = names(brep);
        bends.iter().try_for_each(|name| self.can_unroll(name))?;
        let face = &brep.faces[up];
        let out = brep.normal(up, face.inside);
        let made = Unrolled {
            body: String::new(),
            folded: solid.clone(),
            bends,
            still: face.inside - out * BESIDE,
            k: self.rule()?.k,
        };
        let parts = self.roll_out(&made)?;
        let mut flat = parts[0].flat.clone();
        for part in &parts[1..] {
            flat = self.made(Job::Combined(flat, part.flat.clone(), Op::Union))?.solid.clone();
        }
        let sum: f64 = parts.iter().map(|part| part.flat.facet_volume()).sum();
        if (flat.facet_volume() - sum).abs() > NEAR * (1.0 + sum) {
            return Err(ModelError::model(
                "Rolled out, parts of the sheet lie on one another: it cannot be cut in one.",
            ));
        }
        let thickness = self.measure(&self.rule()?, Length::Thickness);
        let place = lies(&Brep::of(&flat), face.inside, out, along)?;
        let bends = parts.iter().filter_map(|part| line(part, &place)).collect();
        Ok(FlatPattern { solid: Arc::new(flat.moved(&place.inverse())), thickness, bends })
    }
}

/// Where a flat pattern has its origin and its axes, by the edges of the face it has at a place.
fn lies(flat: &Brep, at: V3, up: V3, along: V3) -> Result<Frame> {
    let level = |f: usize| {
        let here = flat.faces[f].inside;
        matches!(flat.surface(f), Surface::Plane { .. })
            && flat.normal(f, here).dot(up) > 1.0 - 1e-9
            && (here - at).dot(up).abs() < NEAR
    };
    let [top] = (0..flat.faces.len()).filter(|&f| level(f)).collect::<Vec<_>>()[..] else {
        return Err(ModelError::needs_fusion("A flat pattern whose sides are not one face each"));
    };
    let seen = Frame::new(at, up, along);
    let border = flat.faces[top].loops.first().into_iter().flatten().map(|&(e, forward)| {
        let points = flat.edges[e as usize].points.iter().map(|p| seen.flat(*p));
        let points: Vec<V2> = if forward { points.collect() } else { points.rev().collect() };
        (matches!(flat.edges[e as usize].curve, EdgeCurve::Line), points)
    });
    let border: Vec<(bool, Vec<V2>)> = border.collect();
    let around: f64 = border.iter().flat_map(|(_, p)| p.windows(2)).map(|w| w[0].cross(w[1])).sum();
    let sides = border.iter().filter(|(straight, _)| *straight).map(|(_, p)| {
        let ends = [p[0], p[p.len() - 1]];
        if around > 0.0 { ends } else { [ends[1], ends[0]] }
    });
    let sides: Vec<[V2; 2]> = sides.collect();
    let longest = sides.iter().map(|[a, b]| a.dist(*b)).fold(0.0, f64::max);
    let mut best: Option<([V2; 2], f64)> = None;
    for side in sides.iter().filter(|[a, b]| a.dist(*b) > longest - NEAR) {
        let keeps = (side[1] - side[0]).unit().x;
        if best.is_none_or(|(_, most)| keeps > most + 1e-9) {
            best = Some((*side, keeps));
        }
    }
    let Some(([from, to], _)) = best else { return Ok(seen) };
    let way = (to - from).unit();
    Ok(Frame::new(seen.at(from), up, seen.x * way.x + seen.y * way.y))
}

/// The line in the middle of a bend, as wide as the bend is there.
fn line(part: &Part, place: &Frame) -> Option<BendLine> {
    let bend = part.bend.as_ref()?;
    let middle = 0.5 * bend.angle;
    let sides = bend.outline.iter().flat_map(|b| (0..b.len()).map(|i| (b[i].0, b[(i + 1) % b.len()].0)));
    let mut ends: Vec<f64> = sides.filter(|(a, b)| (a.x > middle) != (b.x > middle)).map(|(a, _)| a.y).collect();
    ends.sort_by(f64::total_cmp);
    let plan = place.inverse().then(&part.to_flat).then(&bend.plan());
    let at = |y: f64| {
        let p = plan.at(v2(middle * bend.flat, y));
        v2(p.x, p.y)
    };
    let lines = ends.as_chunks::<2>().0.iter().map(|pair| pair.map(at)).collect();
    // Its inner side is the one that it bends towards.
    Some(BendLine { lines, up: plan.z.z < 0.0, angle: bend.angle, radius: bend.radii[0] })
}
