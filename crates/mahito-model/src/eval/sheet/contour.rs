//! Contour flanges: a sheet along open lines, with a bend at every corner.

use mahito_kernel::build::tangents;
use mahito_kernel::curves::Drawn;
use mahito_kernel::{Curve, V2};

use super::bends::{NEAR, Runs, polygon, sector};
use super::{Arc, ModelError, Operation, Result, Way, Work};
use crate::sheet::{Contour, Length, Reach, Side};

impl Work<'_> {
    pub(super) fn contour(&mut self, c: &Contour) -> Result<()> {
        let rule = self.rule()?;
        let t = self.measure(&rule, Length::Thickness);
        let r = self.bend_radius(&rule, c.radius.as_ref())?;
        let plane = self.feature_frame(&c.sketch)?;
        let along = match &c.reach {
            Reach::One(d) => {
                let d = self.value(d);
                [d.min(0.0), d.max(0.0)]
            }
            Reach::Symmetric(d) => {
                let d = self.value(d).abs();
                [-d, d]
            }
            Reach::Sides(both) => {
                let [one, two] = both.each_ref().map(|d| self.value(d));
                if one < 0.0 || two < 0.0 {
                    return Err(ModelError::needs_fusion(
                        "A contour flange with a distance below zero to one of two sides",
                    ));
                }
                [-two, one]
            }
        };
        if along[1] - along[0] < NEAR {
            return Err(ModelError::model("The contour flange has no width."));
        }
        let back = matches!(&c.reach, Reach::One(d) if self.value(d) < 0.0);
        let pieces = bent(&self.lines(c)?, t, r, c.side)?;
        let mut solids = Vec::new();
        for (name, outline) in pieces {
            solids.push(self.strip(
                &plane,
                outline,
                along,
                &|i| format!("{name}:{}", ["right", "head", "left", "foot", "low", "high"][i]),
                Runs::Along { bend: name.starts_with("bend"), left: c.side != Side::Two, back },
            )?);
        }
        let first = solids.remove(0);
        let sheet = self.put_on(first, &solids, false)?;
        self.operate(&Arc::clone(&sheet), Operation::New, None).map(|_| ())
    }

    /// The curves of the path, each from where the one before it ends.
    fn lines(&self, c: &Contour) -> Result<Vec<Curve>> {
        let lost = || ModelError::new("LOST_REFERENCE", "A line of the contour is no longer in its sketch.");
        let sketch = self.model.doc.sketch(&c.sketch).ok_or_else(lost)?;
        let plain = |id: &String| match sketch.geometry(sketch.curve(id).ok_or_else(lost)?) {
            Drawn::Plain(curve) => Ok(curve),
            _ => Err(ModelError::needs_fusion("A contour flange along an ellipse or a spline")),
        };
        let drawn = c.curves.iter().map(plain).collect::<Result<Vec<Curve>>>()?;
        let ends = |c: &Curve| [c.at(0.0), c.at(1.0)];
        let mut path: Vec<Curve> = Vec::new();
        for (i, curve) in drawn.iter().enumerate() {
            let turned = match (path.last(), drawn.get(i + 1)) {
                (Some(before), _) => curve.at(1.0).dist(before.at(1.0)) < curve.at(0.0).dist(before.at(1.0)),
                (None, Some(next)) => ends(next).iter().any(|p| p.dist(curve.at(0.0)) < NEAR),
                (None, None) => false,
            };
            let curve = if turned { curve.reversed() } else { *curve };
            if path.last().is_some_and(|before| before.at(1.0).dist(curve.at(0.0)) > NEAR) {
                return Err(ModelError::model(
                    "The lines of a contour flange have to be connected, one after the other.",
                ));
            }
            path.push(curve);
        }
        if let [first, .., last] = &path[..]
            && last.at(1.0).dist(first.at(0.0)) < NEAR
        {
            return Err(ModelError::needs_fusion("A contour flange whose lines close up again"));
        }
        // Which side of the lines the sheet is on goes by the way they were drawn.
        let same = |(now, was): &(&Curve, &Curve)| now.at(0.0).dist(was.at(0.0)) < NEAR;
        let straight = || path.iter().zip(&drawn).filter(|(c, _)| matches!(c, Curve::Line { .. }));
        match (straight().count(), straight().filter(same).count()) {
            (0, _) => Err(ModelError::needs_fusion("A contour flange of arcs only")),
            (n, forward) if n == forward => Ok(path),
            (_, 0) => Ok(path.iter().rev().map(Curve::reversed).collect()),
            _ => Err(ModelError::needs_fusion(
                "A contour whose lines were not all drawn the same way along it, each from the end of the last,",
            )
            .way(Way::HeadToTail)),
        }
    }
}

/// The walls and bends of a sheet along lines, by their sections. The lines are one of its faces, or its middle.
fn bent(path: &[Curve], t: f64, r: f64, side: Side) -> Result<Vec<(String, Vec<Curve>)>> {
    // From where to where the sheet is, to the left of the lines.
    let (low, high) = match side {
        Side::One => (-t, 0.0),
        Side::Two => (0.0, t),
        Side::Centre => (-0.5 * t, 0.5 * t),
    };
    // How far each corner turns to the left, and how much of the lines its bend takes on both sides.
    let mut corners = Vec::new();
    for pair in path.windows(2) {
        let ((_, d), (e, _)) = (tangents(&pair[0]), tangents(&pair[1]));
        let turn = d.unit().cross(e.unit()).atan2(d.unit().dot(e.unit()));
        let lines = pair.iter().all(|c| matches!(c, Curve::Line { .. }));
        corners.push(match turn.abs() {
            a if a < 1e-7 && !lines => None,
            a if a < 1e-7 => {
                return Err(ModelError::needs_fusion("A contour with a line that goes straight on in another"));
            }
            _ if !lines => return Err(ModelError::needs_fusion("A contour with a corner at the end of an arc")),
            a if a > std::f64::consts::PI - 1e-6 => {
                return Err(ModelError::model("The contour goes back over itself."));
            }
            a => {
                let c = if turn > 0.0 { high + r } else { r - low };
                Some((turn, c, c * (0.5 * a).tan()))
            }
        });
    }
    let taken = |i: Option<usize>| i.and_then(|i| corners.get(i).copied().flatten()).map_or(0.0, |(_, _, set)| set);
    let mut out = Vec::new();
    for (i, curve) in path.iter().enumerate() {
        let mut end = curve.at(1.0);
        match *curve {
            Curve::Line { a, b } => {
                let d = (b - a).unit();
                let l: V2 = d.left();
                let (from, to) = (a + d * taken(i.checked_sub(1)), b - d * taken(Some(i)));
                if (to - from).dot(d) < NEAR {
                    return Err(ModelError::needs_fusion("A contour with a line that is shorter than its bends take"));
                }
                end = to;
                let outline = [from + l * low, to + l * low, to + l * high, from + l * high];
                out.push((format!("wall.{i}"), polygon(&outline)));
            }
            Curve::Arc { c, r, start, sweep } => {
                let radii = if sweep > 0.0 { [r - high, r - low] } else { [r + low, r + high] };
                if radii[0] < NEAR {
                    return Err(ModelError::model("An arc of the contour is tighter than the sheet is thick."));
                }
                out.push((format!("arc.{i}"), sector(c, radii, start, sweep)));
            }
        }
        if let Some((turn, c, _)) = corners.get(i).copied().flatten() {
            let to_centre = tangents(curve).1.unit().left() * turn.signum();
            let away = to_centre * -1.0;
            out.push((format!("bend.{i}"), sector(end + to_centre * c, [r, r + t], away.angle(), turn)));
        }
    }
    Ok(out)
}
