//! What an extrusion sweeps, from one height over its profile to another.

use mahito_kernel::{Bounds, Ends, Frame, Profile, Ways};
use std::f64::consts::{FRAC_PI_2, TAU};

use super::{ModelError, Recipe, Result, Work, backwards};
use crate::doc::{Direction, Extent, Extrude, Far, Side};

/// Marks the ends that lie in the plane of the profile, or in that of its sketch, where those are two, where it is
/// a face instead, or where only a wall goes along it. In which of them Fusion gives an end the axes of the sketch
/// is not known, and neither are the axes on the sides of such a wall.
pub(super) fn unsure(shape: &mut Recipe, sketch: &Frame, e: &Extrude) {
    let (plane, [from, to], ends) = match shape {
        Recipe::Prism { plane, from, to, ends, .. } => (plane, [*from, *to], ends),
        Recipe::Opening { plane, slabs, ends, .. } => (plane, [slabs[0].from, slabs[slabs.len() - 1].to], ends),
        Recipe::Without { whole, less } => {
            unsure(whole, sketch, e);
            return less.iter_mut().for_each(|part| unsure(part, sketch, e));
        }
        _ => return,
    };
    ends.unknown[0] |= e.thin.is_some();
    let over = |height: f64| (plane.o + plane.z * height - sketch.o).dot(sketch.z).abs();
    if e.faces.is_empty() && e.thin.is_none() && over(0.0) < 1e-9 {
        return;
    }
    for (unknown, height) in ends.unknown[1..].iter_mut().zip([from, to]) {
        *unknown = height.abs() < 1e-7 || over(height) < 1e-7;
    }
}

impl Work<'_> {
    /// What a profile sweeps, where the edges in the plane of its sketch run as in Fusion. Those of a face or in any
    /// other plane run by the ranks, as do all where it goes to both sides: how Fusion has them is not known.
    pub(super) fn drawn(&mut self, e: &Extrude, plane: Frame, profile: &Profile) -> Result<Vec<Recipe>> {
        let mut parts = self.spans(e, plane, profile)?;
        let up = match &e.extent {
            Extent::Distance { distance, .. } => self.value(distance) >= 0.0,
            Extent::All { direction } if *direction != Direction::Both => *direction == Direction::Positive,
            _ => return Ok(parts),
        };
        if e.forward && e.faces.is_empty() && e.start.is_none() {
            let settled = self.settled(&e.profiles, &plane, profile, up);
            for part in &mut parts {
                if let Recipe::Prism { ends, taper, .. } = part {
                    ends.ways = Ways::Settled(settled.clone());
                    self.otherwise |= *taper != 0.0 && profile.loops.len() > 1;
                }
            }
        }
        Ok(parts)
    }

    /// What a profile sweeps, in one piece or in one for each side.
    pub(super) fn spans(&self, e: &Extrude, plane: Frame, profile: &Profile) -> Result<Vec<Recipe>> {
        let tapered = matches!(&e.extent, Extent::Distance { taper, .. } if self.value(taper) != 0.0);
        let ends = |ranks| self.ends(if tapered { [-1, -1] } else { ranks }, Ways::Old, plane.y);
        let straight = |from: f64, to: f64, taper: f64, ends: Ends| {
            vec![Recipe::Prism { plane, profile: profile.clone(), from, to, taper, ends }]
        };
        let back = |to: f64, taper: f64, ends: Ends| {
            let (plane, profile) = backwards(&plane, profile);
            vec![Recipe::Prism { plane, profile, from: 0.0, to, taper, ends }]
        };
        Ok(match &e.extent {
            Extent::Distance { distance, taper } => {
                let (d, t) = (self.value(distance), self.value(taper));
                if d >= 0.0 { straight(0.0, d, t, ends([-1, 1])) } else { back(-d, t, ends([1, 1])) }
            }
            Extent::Symmetric { distance, taper, full } => {
                let d = self.value(distance) * if *full { 0.5 } else { 1.0 };
                let t = self.value(taper);
                if t.abs() < 1e-12 {
                    straight(-d, d, 0.0, ends([1, 1]))
                } else {
                    self.leaning(plane, profile, [d.abs(), d.abs()], [t, t])?
                }
            }
            Extent::Sides { one, two } => {
                let [a, b] = self.reaches_to(&plane, [one, two])?;
                let tapers = [self.value(&one.taper), self.value(&two.taper)];
                if tapers.iter().any(|t| t.abs() > 1e-12) {
                    self.leaning(plane, profile, [a, b], tapers)?
                } else {
                    straight(-b, a, 0.0, ends([1, 1]))
                }
            }
            Extent::All { direction } => {
                let reach = self.through(&plane)?;
                match direction {
                    Direction::Positive => straight(0.0, reach, 0.0, ends([-1, 1])),
                    Direction::Negative => back(reach, 0.0, ends([1, 1])),
                    Direction::Both => straight(-reach, reach, 0.0, ends([1, 1])),
                }
            }
        })
    }

    /// Whether an extrusion can go as far, and lean as much, as it is to.
    pub(super) fn within_reach(&self, e: &Extrude) -> Result<()> {
        let tapers = match &e.extent {
            Extent::Distance { taper, .. } | Extent::Symmetric { taper, .. } => vec![taper],
            Extent::Sides { one, two } => vec![&one.taper, &two.taper],
            Extent::All { .. } => Vec::new(),
        };
        if tapers.into_iter().any(|t| self.value(t).abs() > FRAC_PI_2 - 1e-6) {
            return Err(ModelError::model("A taper is less than 90 degrees, inwards or outwards."));
        }
        Ok(())
    }

    /// How far the two sides go.
    pub(super) fn reaches_to(&self, plane: &Frame, [one, two]: [&Side; 2]) -> Result<[f64; 2]> {
        let to = |side: &Side| match &side.end {
            Far::Distance(distance) => Ok(self.value(distance)),
            Far::All {} => self.through(plane),
        };
        Ok([to(one)?, to(two)?])
    }

    /// Where a revolution begins, and by how much it turns from there, that goes so far towards the normal of
    /// its profile and so far against it. Either can be below zero, and then the profile is not in it.
    pub(super) fn turned_both_ways(&self, along: f64, against: f64) -> Result<(f64, f64)> {
        let sweep = along + against;
        if sweep > TAU - 1e-9 {
            return Ok((0.0, TAU));
        }
        if sweep < 0.0 {
            return Err(ModelError::needs_fusion("A revolution whose two angles pass one another"));
        }
        Ok((-against, sweep))
    }

    /// How far it is through everything, whichever way. A mirror or pattern can turn the feature round, so
    /// it is not less one way than the other.
    pub(super) fn through(&self, plane: &Frame) -> Result<f64> {
        let bounds = Bounds::of(self.own().flat_map(|b| {
            let b = b.solid.bounds();
            [b.min, b.max]
        }));
        if bounds.size() == 0.0 {
            return Err(ModelError::model("There is no body to go through."));
        }
        Ok(bounds.size() + (bounds.centre() - plane.o).len() + 1.0)
    }

    /// What a profile sweeps so far along its plane's normal and so far against it, leaning outwards by
    /// an angle on each side. The section that keeps its size is the profile, also if one of the two is
    /// below zero and it is not in the solid.
    pub(super) fn leaning(
        &self,
        plane: Frame,
        profile: &Profile,
        [along, against]: [f64; 2],
        tapers: [f64; 2],
    ) -> Result<Vec<Recipe>> {
        let (behind, flipped) = backwards(&plane, profile);
        // The ends of a side that does not lean rank as those of any other extrusion.
        // Which way the walls against the normal count as extruded is not known.
        let ends = |start: &str, end: &str, taper: f64, unknown: bool| {
            let rank = if taper.abs() < 1e-12 { 1 } else { -1 };
            Ends {
                start: self.label(start),
                end: self.label(end),
                ranks: [rank; 2],
                ways: Ways::Old,
                up: plane.y,
                unknown: [unknown, false, false],
            }
        };
        let prism = |plane, profile: &Profile, from: f64, to: f64, taper: f64, ends| -> Result<Recipe> {
            let profile = profile.grown(from * taper.tan())?;
            Ok(Recipe::Prism { plane, profile, from, to, taper, ends })
        };
        let (low, high) = ((-against).min(along), along.max(-against));
        Ok(if low >= 0.0 || (tapers[0] + tapers[1]).abs() < 1e-12 {
            vec![prism(plane, profile, low, high, tapers[0], ends("start", "end", tapers[0], false))?]
        } else if high <= 0.0 {
            vec![prism(behind, &flipped, -high, -low, tapers[1], ends("end", "start", tapers[1], true))?]
        } else {
            // The walls of the two sides are faces of their own. The first outrank the second, as an end that is
            // joined to something passes its rank on.
            let mut first = ends("middle", "end", tapers[0], false);
            first.ranks[0] = -1;
            vec![
                prism(plane, profile, 0.0, high, tapers[0], first)?,
                prism(behind, &flipped, 0.0, -low, tapers[1], ends("middle", "start", tapers[1], true))?,
            ]
        })
    }
}
