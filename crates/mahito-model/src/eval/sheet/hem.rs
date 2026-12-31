//! Hems: the edge of a sheet folded back.

use std::f64::consts::PI;

use mahito_kernel::{Curve, v2};

use super::bends::{Beside, NEAR, Runs, Side, polygon, sector};
use super::{ModelError, Result, Way, Work};
use crate::sheet::{BendPosition, Hem, HemShape, Length};

/// The radius inside a flat hem. Fusion does not make it nothing.
const CLOSED: f64 = 0.001;

/// A piece of the section of a hem: x from where its first bend begins out of the sheet, y from the face of the
/// sheet that it turns away from.
type Piece = (&'static str, Vec<Curve>);

/// The radius inside the first bend, and the pieces from the sheet to the tip.
type Fold = (f64, Vec<Piece>);

impl Work<'_> {
    pub(super) fn hem(&mut self, h: &mut Hem) -> Result<()> {
        let rule = self.rule()?;
        let t = self.measure(&rule, Length::Thickness);
        let (body, e) = self.edge(&mut h.edge)?;
        let side = Side::of(&body, e, t, h.flipped)?;
        let (r, pieces) = self.fold(&h.shape, t)?;
        let back = match h.position {
            BendPosition::Start => 0.0,
            BendPosition::Tangent => r + t,
            _ => {
                return Err(ModelError::model(
                    "The bend of a hem begins at the start of the edge or is tangent to its side.",
                )
                .way(Way::HemPosition));
            }
        };
        let mut sheet = body.solid.clone();
        if back > 0.0 {
            if side.corners.iter().any(|c| matches!(c.kind, Beside::Bend { .. })) {
                return Err(ModelError::needs_fusion(
                    "A hem set back from its edge, where another bend is in the way,",
                ));
            }
            if !side.corners.iter().all(|c| c.is_square()) {
                return Err(ModelError::needs_fusion(
                    "A hem set back from its edge, where the next side is not square to that,",
                ));
            }
            let strip = [v2(0.0, 0.0), v2(side.width, 0.0), v2(side.width, -back), v2(0.0, -back)];
            let strip = self.slab(&side.plan(), polygon(&strip), [0.0, t], &|i| format!("back:{i}"))?;
            sheet = self.trim(sheet, &[strip], "Setting back a hem")?;
        }
        let mut frame = side.frame;
        frame.o = frame.o - frame.x * back;
        let [low, high] = side.low_first(["one", "two"]);
        let mut solids = Vec::new();
        let (base, y) = (side.rank(back), side.usual_y());
        for (i, (name, outline)) in pieces.into_iter().enumerate() {
            solids.push(self.strip(
                &frame,
                outline,
                [0.0, side.width],
                &|i| format!("{name}:{}", ["out", "head", "in", "foot", low, high][i]),
                // Each piece comes before the one it goes on from.
                Runs::Edge { turned: h.flipped, back: [false; 2], base: base + 3 * i as i32, y },
            )?);
        }
        let whole = self.put_on(sheet, &solids, false)?;
        self.replace(&body.id, super::lumps(&whole));
        Ok(())
    }

    /// The section of a hem.
    fn fold(&self, shape: &HemShape, t: f64) -> Result<Fold> {
        let above = |q, what: &str| {
            let v = self.value(q);
            if v < NEAR { Err(ModelError::model(format!("The {what} of a hem has to be above zero."))) } else { Ok(v) }
        };
        match shape {
            HemShape::Flat { length } => folded(CLOSED, above(length, "length")?, t),
            HemShape::Open { length, gap } => folded(0.5 * above(gap, "gap")?, above(length, "length")?, t),
            HemShape::Rolled { radius, angle } => rolled(above(radius, "radius")?, above(angle, "angle")?, t),
            HemShape::Teardrop { radius, length, gap } => {
                teardrop(above(radius, "radius")?, above(length, "length")?, above(gap, "gap")?, t)
            }
            HemShape::Rope { length, gap, radius } => {
                rope(above(length, "length")?, above(gap, "gap")?, above(radius, "radius")?, t)
            }
            HemShape::Double { gap, length, setback } => {
                double(above(gap, "gap")?, above(length, "length")?, above(setback, "setback")?, t)
            }
        }
    }
}

fn short() -> ModelError {
    ModelError::model("The hem is too short for its bends: give it a greater length.")
}

/// A flat piece, between two heights and from where it begins to its tip.
fn wall(from: f64, to: f64, y: f64, t: f64) -> Vec<Curve> {
    let (inner, outer) = (y, y + t);
    polygon(&[v2(from, outer), v2(to, outer), v2(to, inner), v2(from, inner)])
}

/// Half a turn and a wall back over the sheet.
fn folded(r: f64, length: f64, t: f64) -> Result<Fold> {
    let tip = r + t - length;
    if tip > -NEAR {
        return Err(short());
    }
    let bend = sector(v2(0.0, r + t), [r, r + t], -0.5 * PI, PI);
    Ok((r, vec![("bend.0", bend), ("wall.0", wall(0.0, tip, t + 2.0 * r, t))]))
}

fn rolled(r: f64, a: f64, t: f64) -> Result<Fold> {
    if a > 2.0 * PI - 1e-6 {
        return Err(ModelError::needs_fusion("A hem rolled up all round"));
    }
    if a > PI && (r + t) * (1.0 - a.cos()) < t + NEAR {
        return Err(ModelError::needs_fusion("A hem that rolls round until it touches the sheet"));
    }
    Ok((r, vec![("bend.0", sector(v2(0.0, r + t), [r, r + t], -0.5 * PI, a))]))
}

/// More than half a turn, and a wall that comes back to the sheet.
fn teardrop(r: f64, length: f64, g: f64, t: f64) -> Result<Fold> {
    let (f, l) = closing(r, length, g, t)?;
    let c = v2(0.0, r + t);
    let (out, on) = (v2(-f.sin(), f.cos()), v2(-f.cos(), -f.sin()));
    let (inner, outer) = (c + out * r, c + out * (r + t));
    let wall = polygon(&[outer, outer + on * l, inner + on * l, inner]);
    Ok((r, vec![("bend.0", sector(c, [r, r + t], -0.5 * PI, PI + f)), ("wall.0", wall)]))
}

/// A bend away from the sheet, another the other way, and a wall over the sheet.
fn rope(l: f64, g: f64, r: f64, t: f64) -> Result<Fold> {
    if g > 2.0 * r - NEAR {
        return Err(ModelError::model("The gap of a rope hem has to be less than twice its radius."));
    }
    let (one, up) = (v2(0.0, t + r), t + g);
    let two = v2(-((2.0 * r + t).powi(2) - up * up).sqrt(), t + r + up);
    let (turn, tip) = ((two - one).angle(), r + t - l);
    if two.x - tip < NEAR {
        return Err(short());
    }
    Ok((
        r,
        vec![
            ("bend.0", sector(one, [r, r + t], -0.5 * PI, turn + 0.5 * PI)),
            ("bend.1", sector(two, [r, r + t], turn + PI, 0.5 * PI - turn)),
            ("wall.0", wall(two.x, tip, up, t)),
        ],
    ))
}

/// Up, back over the sheet, and under itself again.
fn double(g: f64, l: f64, s: f64, t: f64) -> Result<Fold> {
    let r = 0.5 * g;
    let (top, far) = (2.0 * t + 1.5 * g, 2.0 * (r + t) - l);
    let ring = |x: f64, y: f64, start: f64, sweep: f64| sector(v2(x, y), [r, r + t], start * PI, sweep * PI);
    if far > -NEAR || r - s - far < NEAR {
        return Err(short());
    }
    let upright = [v2(r + t, r + t), v2(r + t, top), v2(r, top), v2(r, r + t)];
    Ok((
        r,
        vec![
            ("bend.0", ring(0.0, r + t, -0.5, 0.5)),
            ("wall.0", polygon(&upright)),
            ("bend.1", ring(0.0, top, 0.0, 0.5)),
            ("wall.1", wall(0.0, far, 2.0 * t + 2.0 * g, t)),
            ("bend.2", ring(far, top, 0.5, 1.0)),
            // The bottom of the sheet is outside here.
            ("wall.2", polygon(&[v2(far, t + g), v2(r - s, t + g), v2(r - s, 2.0 * t + g), v2(far, 2.0 * t + g)])),
        ],
    ))
}

/// How far a teardrop hem turns past half a turn, and how long its wall is.
fn closing(r: f64, length: f64, g: f64, t: f64) -> Result<(f64, f64)> {
    let (a, b) = (length - r - t, r - g);
    let odd = || {
        ModelError::model(
            "A teardrop hem of this length, radius and gap does not close: the gap has to be less than twice the \
             radius, and the length enough to come back to the sheet.",
        )
    };
    // Both conditions, for where the tip is, without the length of the wall in them.
    let off = |f: f64| a * f.sin() - b * f.cos() - r - t * f.sin().powi(2);
    if g > 2.0 * r - NEAR || a < NEAR {
        return Err(odd());
    }
    let step = 0.5 * PI / 256.0;
    let place =
        (0..256).find(|i| off(f64::from(*i) * step) <= 0.0 && off(f64::from(i + 1) * step) > 0.0).ok_or_else(odd)?;
    let (mut low, mut high) = (f64::from(place) * step, f64::from(place + 1) * step);
    for _ in 0..80 {
        let middle = 0.5 * (low + high);
        if off(middle) > 0.0 { high = middle } else { low = middle }
    }
    let f = 0.5 * (low + high);
    let l = (r + r * f.cos() - g) / f.sin();
    if l < NEAR { Err(odd()) } else { Ok((f, l)) }
}
