//! What an extrusion sweeps, from one height over its profile to another.

use mahito_kernel::{Ends, Frame, Profile, Ways};

use super::{ModelError, Recipe, Result, Work, backwards};
use crate::doc::Extent;

impl Work<'_> {
    /// Whether the walls of an extrusion can lean as they are to.
    pub(super) fn within_reach(&self, extent: &Extent) -> Result<()> {
        let tapers = match extent {
            Extent::Distance { taper, .. } | Extent::Symmetric { taper, .. } => vec![taper],
            Extent::Sides { one, two } => vec![&one.taper, &two.taper],
            Extent::All { .. } => Vec::new(),
        };
        if tapers.into_iter().any(|t| self.value(t).abs() > std::f64::consts::FRAC_PI_2 - 1e-6) {
            return Err(ModelError::model("A taper is less than 90 degrees, inwards or outwards."));
        }
        Ok(())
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
