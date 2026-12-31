//! The flat pattern of a sheet metal body as a file: DXF with a layer for the bends each way, or STEP.

use mahito_kernel::{
    Bounds, Brep, Curve, Edge, Ends, Frame, KernelError, Op, Profile, Registry, Solid, V3, Ways, combine, prism, v2,
};
use mahito_model::eval::{BendLine, FlatPattern, Way};
use mahito_script::Failure;
use serde_json::{Value as Json, json};

use crate::dxf::{Layer, Path, SAME, SIDES, file, outline, outward, seen, side};
use crate::export::{self, MM, Part, Product};
use crate::{Got, Obj, State, needs_fusion};

use super::way;

/// Heights closer than this are the same.
const NEAR: f64 = 1e-6;

impl State {
    pub(crate) fn flat_pattern(&mut self, what: &Obj, view: Option<&str>, step: bool) -> Got<(Vec<u8>, Json)> {
        let Obj::Body(path, id) = what else {
            return Err(Failure::new("TYPE_ERROR", "Only a body has a flat pattern."));
        };
        let brep = self.site(path, id)?.brep;
        if !self.is_sheet(id)? {
            return Err(Failure::new("MODEL_ERROR", "Only sheet metal has a flat pattern, and this body is none.")
                .hint(
                    "Sheet metal begins with a base or a contour flange. A dxf without a flat pattern is of one face.",
                ));
        }
        let up = self.facing(&brep, view)?;
        let out = outward(&brep, up);
        let flat = self.model.flat_pattern(id, up, seen(out).x).map_err(crate::failure)?;
        let rounded = |x: f64| (x * 1e6).round() / 1e6 + 0.0;
        let told = |b: &BendLine| {
            let way = if b.up { "up" } else { "down" };
            let lines: Vec<_> = b.lines.iter().map(|ends| ends.map(|p| [p.x, p.y].map(|x| rounded(x * MM)))).collect();
            let (angle, radius) = (rounded(b.angle.to_degrees()), rounded(b.radius * MM));
            json!({ "way": way, "angle_deg": angle, "radius_mm": radius, "lines_mm": lines })
        };
        let mut about = match side(out) {
            Some((name, _)) => json!({ "view": name }),
            None => json!({ "normal": out.array().map(rounded) }),
        };
        about["bends"] = flat.bends.iter().map(told).collect();
        let sheet = Brep::of(&flat.solid);
        if step {
            let name = self.name_of(what).unwrap_or_default();
            let bodies = vec![Part { name: name.clone(), brep: sheet.into() }];
            let file = export::step(&[Product { name, bodies, children: Vec::new() }]);
            return Ok((file.map_err(|e| crate::failure(e.into()))?.into_bytes(), about));
        }
        let bends = |up: bool| {
            let lines = flat.bends.iter().filter(|b| b.up == up).flat_map(|b| &b.lines);
            lines.map(|&[a, b]| vec![Curve::Line { a, b }.into()]).collect()
        };
        let (cut, left_out) = through(&sheet, &flat)?;
        if left_out > 0 {
            let (what, them) = if left_out == 1 { ("cut or boss does", "it") } else { ("cuts or bosses do", "them") };
            let note = format!("{left_out} {what} not go straight through the sheet. The file does not show {them}.");
            about["notes"] = json!([note]);
        }
        let cut: Layer = ("0", "7", cut);
        let layers = [cut, ("BEND_UP", "5", bends(true)), ("BEND_DOWN", "1", bends(false))];
        Ok((file(&layers, &mut about), about))
    }

    /// The side of the sheet that is to look up: the largest one, or the largest that looks to a side of the model.
    fn facing(&self, brep: &Brep, view: Option<&str>) -> Got<usize> {
        let place = |f: usize| side(outward(brep, f)).and_then(|(name, _)| SIDES.iter().position(|(s, _)| *s == name));
        let wanted = view.and_then(|view| SIDES.iter().position(|(name, _)| *name == view));
        let is_side = |f: usize| brep.surface(f).is_plane() && self.model.doc.is_side_of_sheet(brep.label(f));
        let sides = (0..brep.faces.len()).filter(|&f| is_side(f) && (view.is_none() || place(f) == wanted));
        let sides: Vec<usize> = sides.collect();
        let most = sides.iter().map(|&f| brep.faces[f].area).fold(0.0, f64::max);
        // Of several, the one that a person would look at.
        let largest = sides.into_iter().filter(|&f| brep.faces[f].area >= most * (1.0 - SAME));
        largest.min_by_key(|&f| place(f).unwrap_or(SIDES.len())).ok_or_else(|| {
            let to = view.map_or_else(String::new, |view| format!(" that looks to the {view}"));
            let message = format!("The sheet has no flat side{to}.");
            Failure::new("BAD_PARAMS", message).hint("Leave the view out for the largest side.")
        })
    }
}

/// What is cut out of the sheet: the outline of where either of its two sides has material. And how much there is
/// that does not go straight through, which this does not show.
fn through(sheet: &Brep, flat: &FlatPattern) -> Got<(Vec<Path>, usize)> {
    let (deep, plane) = (-flat.thickness, Frame::WORLD);
    let is_at = |p: V3, z: f64| (p.z - z).abs() < NEAR;
    let sides_of = |brep: &Brep| {
        [(V3::Z, 0.0), (-V3::Z, deep)].map(|(up, z)| -> Vec<usize> {
            let is = |f: &usize| brep.surface(*f).is_plane() && outward(brep, *f).dist(up) < 1e-9;
            (0..brep.faces.len()).filter(is).filter(|&f| is_at(brep.faces[f].inside, z)).collect()
        })
    };
    // The walls of a straight cut have edges in both sides, and lines from the one to the other.
    let is_straight = |f: usize| {
        let round = || sheet.faces[f].loops.iter().flatten().map(|(e, _)| &sheet.edges[*e as usize]);
        let within = |e: &Edge| {
            let [a, b] = [e.points[0], e.points[e.points.len() - 1]];
            let level = |z: f64| e.points.iter().all(|&p| is_at(p, z));
            level(0.0) || level(deep) || (is_at(a, 0.0) && is_at(b, deep)) || (is_at(a, deep) && is_at(b, 0.0))
        };
        let points = || round().flat_map(|e| &e.points);
        let reaches = [0.0, deep].iter().all(|&z| points().any(|&p| is_at(p, z)));
        reaches && round().all(within) && points().all(|&p| sheet.normal(f, p).z.abs() < 1e-9)
    };
    let [tops, unders] = sides_of(sheet);
    let mut rest = (0..sheet.faces.len()).filter(|f| !tops.contains(f) && !unders.contains(f));
    if let ([top], true) = (&tops[..], rest.all(is_straight)) {
        return Ok((outline(sheet, *top, &plane)?, 0));
    }

    let ends = Ends {
        start: "low".into(),
        end: "high".into(),
        ranks: [-1, 1],
        ways: Ways::RANKS,
        up: V3::ZERO,
        unknown: [false; 3],
    };
    let plate = |loops| prism(&mut Registry::default(), &plane, &Profile::new(loops), deep, 0.0, 0.0, &ends);
    let both = |a: &Solid, b: &Solid, op: Op| combine(a, b, op).map_err(broken);
    // What stands on both sides of the sheet at one place is material in it, though neither side has a face there.
    let around = Bounds::of(sheet.solid.points.iter().copied());
    let [low, high] = [around.min - V3::from([1.0; 3]), around.max + V3::from([1.0; 3])];
    let corners = [v2(low.x, low.y), v2(high.x, low.y), v2(high.x, high.y), v2(low.x, high.y)];
    let edges = (0..4).map(|i| (Curve::Line { a: corners[i], b: corners[(i + 1) % 4] }, "".into())).collect();
    let slab = plate(vec![edges]).map_err(broken)?;
    let within = both(&sheet.solid, &slab, Op::Intersection)?;
    let bosses = both(&sheet.solid, &slab, Op::Difference)?;

    let mut either = Solid::default();
    let cut = Brep::of(&within);
    for f in sides_of(&cut).concat() {
        let plain = |path: Path| path.iter().map(|c| Some((c.plain()?, "".into()))).collect::<Option<Vec<_>>>();
        let loops: Option<Vec<_>> = outline(&cut, f, &plane)?.into_iter().map(plain).collect();
        let loops = loops.ok_or_else(|| odd("An ellipse in a sheet with something in it that does not go through"))?;
        either = both(&either, &plate(loops).map_err(broken)?, Op::Union)?;
    }
    // Between two hollows, one from each side, there can be material that neither side shows.
    let left = both(&within, &either, Op::Difference)?;
    if left.points.iter().any(|p| p.z < -NEAR && p.z > deep + NEAR) {
        return Err(odd("The outline of a sheet that is hollowed out from both sides at one place"));
    }
    let hollows = both(&either, &within, Op::Difference)?;
    let either = Brep::of(&either);
    let tops = (0..either.faces.len()).filter(|&f| either.surface(f).is_plane() && outward(&either, f).z > 0.5);
    let paths = tops.map(|f| outline(&either, f, &plane)).collect::<Got<Vec<_>>>()?;
    Ok((paths.concat(), bosses.lumps().len() + hollows.lumps().len()))
}

fn odd(what: &str) -> Failure {
    needs_fusion(what).hint(way(Way::PlainSheet))
}

fn broken(error: KernelError) -> Failure {
    crate::failure(error.into())
}
