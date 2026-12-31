//! Revolutions that turn until they meet something flat.

use std::f64::consts::{PI, TAU};

use mahito_kernel::between::extremes;
use mahito_kernel::build::Curve;
use mahito_kernel::{Ends, Flat, Frame, Profile, V3, Ways, v2};

use super::datum::corner;
use super::{ModelError, Recipe, Result, Work};
use crate::doc::Target;

/// Where a revolution begins, and by how much it turns from there, that goes so far towards the normal of its
/// profile and so far against it. Either can be below zero, and then the profile is not in it.
pub(super) fn both_ways(along: f64, against: f64) -> Result<(f64, f64)> {
    let sweep = along + against;
    if sweep > TAU - 1e-9 {
        return Ok((0.0, TAU));
    }
    if sweep < 0.0 {
        return Err(ModelError::needs_fusion("A revolution whose two angles pass one another"));
    }
    Ok((-against, sweep))
}

impl Work<'_> {
    /// The plane something means for a profile that turns about the axis `axis.z`.
    fn met(&self, what: &mut Target, axis: &Frame) -> Result<Flat> {
        match what {
            Target::Vertex(vertex) => {
                let at = corner(self.own(), vertex)?;
                let normal = axis.z.cross(at - axis.o);
                if normal.len() < 1e-6 {
                    return Err(ModelError::model("The vertex it goes up to is on the axis."));
                }
                // The plane through it and the axis has another side, which would be met first.
                if (at - axis.o).dot(axis.y) < 1e-6 {
                    return Err(ModelError::needs_fusion("A revolution by half a turn or more up to a vertex"));
                }
                Ok(Flat::through(axis.o, normal.unit()))
            }
            Target::Body(_) => Err(ModelError::needs_fusion("A revolution up to a body")),
            other => self.plane_of(other, "A revolution up to a round face"),
        }
    }

    /// What a profile in the half plane of an axis sweeps from there to where it meets something, which is at
    /// all of its plane, also on the other side of the axis.
    pub(super) fn turned_to(&self, what: &mut Target, axis: Frame, profile: Profile, ends: Ends) -> Result<Recipe> {
        let flat = self.met(what, &axis)?;
        let turned = |sweep: f64| {
            let (profile, ends) = (profile.clone(), ends.clone());
            Recipe::Turned { axis, profile, start: 0.0, sweep, ends, up: V3::ZERO, order: 0 }
        };
        // At an angle the plane is `out · (cos, sin) r + rise h` over the axis, less `d`.
        let (mut out, mut rise, mut d) =
            (v2(flat.n.dot(axis.x), flat.n.dot(axis.y)), flat.n.dot(axis.z), -flat.dist(axis.o));
        if out.len() < 1e-9 {
            return Err(ModelError::model("What it goes up to is square to its axis, and never met."));
        }
        if rise.abs() < 1e-9 && d.abs() < 1e-7 {
            let angle = (-out.x).atan2(out.y).rem_euclid(PI);
            if angle.min(PI - angle) < 1e-9 {
                return Err(ModelError::model("What it goes up to is in the plane of its profile."));
            }
            return Ok(turned(angle));
        }
        let bent = || {
            ModelError::needs_fusion(
                "Revolving a profile with an ellipse or a spline round it up to something its axis is not in",
            )
        };
        let loops = profile.plain().ok_or_else(bent)?;
        let [low, high] = extremes(&loops, v2(out.x, rise), -d);
        if low < 1e-7 && high > -1e-7 {
            return Err(ModelError::needs_fusion(
                "A revolution up to something that touches or cuts through its profile",
            ));
        }
        if low > 0.0 {
            (out, rise, d) = (-out, -rise, -d);
        }
        // Furthest over the plane is what has turned as far as its normal. Everything has to get past it by then.
        let [least, _] = extremes(&loops, v2(out.len(), rise), -d);
        if least < 1e-7 {
            return Err(ModelError::needs_fusion("A revolution up to something that part of its profile never meets"));
        }
        let normal = axis.x * out.x + axis.y * out.y + axis.z * rise;
        let points = loops.iter().flatten().flat_map(|(c, _)| {
            let far = if let Curve::Arc { c, r, .. } = c { c.len() + r } else { 0.0 };
            [c.at(0.0).len(), c.at(1.0).len(), far]
        });
        let far = points.fold(0.0, f64::max) + d.abs() + 1.0;
        let on = Frame::from_normal(axis.o + normal * d, normal);
        let corner = [v2(-far, -far), v2(far, -far), v2(far, far), v2(-far, far)];
        let sides = (0..4).map(|i| (Curve::Line { a: corner[i], b: corner[(i + 1) % 4] }, self.label("beyond")));
        let beyond = Recipe::Prism {
            plane: on,
            profile: Profile::new(vec![sides.collect()]),
            from: 0.0,
            to: 2.0 * far,
            taper: 0.0,
            ends: Ends {
                start: self.label("end"),
                end: self.label("beyond"),
                ranks: [0; 2],
                ways: Ways::RANKS,
                up: V3::ZERO,
                unknown: [false, true, false],
            },
        };
        Ok(Recipe::Without { whole: Box::new(turned(out.angle().rem_euclid(TAU))), less: vec![beyond] })
    }
}
