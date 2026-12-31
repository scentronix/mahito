//! What an extrusion sweeps, from one height over its profile to another.

use mahito_kernel::{Bounds, Ends, Flat, Frame, Profile, UNKNOWN, V3, Ways};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use super::stops::Stopping;
use super::{ModelError, Recipe, Result, Work, backwards};
use crate::doc::{Direction, Extent, Extrude, Far, Side, Start, Target, Until};

/// Where a side of an extrusion ends: at a height over where it starts, or at a plane that slants.
#[derive(Clone, Copy, Debug)]
pub(super) enum Limit {
    Level(f64),
    Flat(Flat),
    /// See [`Reach::stop`].
    Stop,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Sides {
    /// `to` is whether it ends at something.
    One {
        end: Limit,
        to: bool,
        taper: f64,
    },
    Both {
        ends: [Limit; 2],
        tapers: [f64; 2],
    },
}

/// What of the way over a profile an extrusion takes.
#[derive(Clone, Debug)]
pub(super) struct Reach {
    /// The plane it starts from, if that slants. Heights are over it.
    pub from: Option<Flat>,
    /// The round surface it starts from instead.
    pub round: Option<Arc<Stopping>>,
    pub sides: Sides,
    /// What the end is up to that is not a plane.
    pub stop: Option<Arc<Stopping>>,
}

impl Reach {
    /// The heights it goes to, if nothing slants.
    pub fn heights(&self) -> Option<[f64; 2]> {
        let level = |limit: &Limit| if let Limit::Level(height) = limit { Some(*height) } else { None };
        match &self.sides {
            _ if self.from.is_some() || self.round.is_some() => None,
            Sides::One { end, .. } => Some([level(end)?, 0.0]),
            Sides::Both { ends: [one, two], .. } => Some([level(one)?, level(two)?]),
        }
    }

    pub fn tapers(&self) -> [f64; 2] {
        match self.sides {
            Sides::One { taper, .. } => [taper; 2],
            Sides::Both { tapers, .. } => tapers,
        }
    }
}

/// Tells how Fusion lays a sketch on the faces of what an extrusion sweeps: `Ends::laid`. `y` is that of a sketch
/// where its profile is, which one on the start has too, and on the far end of what leans.
pub(super) fn lay(shape: &mut Recipe, e: &Extrude, y: V3, plane: &Frame, reach: &Reach) {
    let flat = |frame: &Frame, height: f64| Flat::through(frame.o + frame.z * height, frame.z);
    let (caps, ends, way) = match shape {
        Recipe::Prism { plane, from, to, ends, .. } => ([flat(plane, *from), flat(plane, *to)], ends, plane.z),
        Recipe::Between { base, top, ends, up, .. } => ([*base, *top], ends, *up),
        Recipe::Opening { plane, slabs, ends, .. } => {
            ([flat(plane, slabs[0].from), flat(plane, slabs[slabs.len() - 1].to)], ends, plane.z)
        }
        Recipe::Without { whole, less } => {
            return less.iter_mut().chain([&mut **whole]).for_each(|part| lay(part, e, y, plane, reach));
        }
        Recipe::Upto { whole, .. } => return lay(whole, e, y, plane, reach),
        Recipe::Turned { .. } | Recipe::Swept { .. } | Recipe::Lofted { .. } | Recipe::Again { .. } => return,
    };
    // On its sides x goes along the start.
    if let Some(from) = reach.from {
        let one = matches!(reach.sides, Sides::One { .. });
        ends.laid[0] = Some(if one { from.n * from.n.dot(way).signum() } else { UNKNOWN });
    } else if reach.round.is_some() {
        ends.laid[0] = Some(UNKNOWN);
    }
    let base = reach.from.unwrap_or(flat(plane, 0.0));
    let on = matches!(e.start, Some(Start::On(_)));
    let start = if on || e.open.is_some() { V3::ZERO } else { y };
    let far = |cap: &Flat| {
        let (taper, to) = match &reach.sides {
            Sides::One { taper, to, .. } => (*taper, *to),
            Sides::Both { ends, tapers } => {
                let at = |limit: &Limit| match limit {
                    Limit::Level(d) => base.same(&Flat { d: cap.d - cap.n.dot(plane.z) * d, ..*cap }),
                    Limit::Flat(flat) => flat.same(cap),
                    Limit::Stop => false,
                };
                let Some(i) = ends.iter().position(at) else { return V3::ZERO };
                let to = matches!(&e.extent, Extent::Sides { one, two } if [one, two][i].until().is_some());
                (tapers[i], to)
            }
        };
        if taper.abs() < 1e-12 || cap.n.cross(plane.z).len() > 1e-9 {
            V3::ZERO
        } else if to || on {
            UNKNOWN
        } else {
            y
        }
    };
    for (laid, cap) in ends.laid[1..].iter_mut().zip(caps) {
        *laid = Some(if cap.same(&base) { start } else { far(&cap) });
    }
}

impl Work<'_> {
    /// Where an extrusion starts and how far it goes from there. The profile counts as if it were in the plane
    /// that is answered.
    pub(super) fn reach(&self, e: &mut Extrude, home: Frame) -> Result<(Frame, Reach)> {
        let mut round = None;
        let (plane, from) = match &mut e.start {
            None => (home, None),
            Some(Start::Offset(offset)) => (Frame { o: home.o + home.z * self.value(offset), ..home }, None),
            Some(Start::On(until)) => match self.stop(until)? {
                Some(start) if matches!(until.what, Target::Face(_)) => {
                    if matches!(&e.extent, Extent::Sides { one, two } if one.until().or(two.until()).is_some()) {
                        return Err(ModelError::needs_fusion(
                            "An extrusion both ways from a round face up to something",
                        ));
                    }
                    round = Some(Arc::new(start));
                    (home, None)
                }
                _ => self.start_on(until, home)?,
            },
        };
        let level = |height: f64| Limit::Level(height);
        let mut stop = None;
        let mut to = |until: &mut Until| match self.stop(until)? {
            Some(stopping) => {
                stop = Some(Arc::new(stopping));
                Ok(Limit::Stop)
            }
            None => self.limit(until, &home, &plane, from.is_some()),
        };
        let sides = match &mut e.extent {
            Extent::Distance { distance, taper } => {
                Sides::One { end: level(self.value(distance)), to: false, taper: self.value(taper) }
            }
            Extent::Symmetric { distance, taper, full } => {
                let d = (self.value(distance) * if *full { 0.5 } else { 1.0 }).abs();
                Sides::Both { ends: [level(d), level(-d)], tapers: [self.value(taper); 2] }
            }
            Extent::To { until, taper } => Sides::One { end: to(until)?, to: true, taper: self.value(taper) },
            Extent::Sides { one, two } => {
                let mut end = |side: &mut Side, way: f64| match &mut side.end {
                    Far::To(until) => to(until),
                    Far::Distance(distance) => Ok(level(way * self.value(distance))),
                    Far::All {} => Ok(level(way * self.through(&plane)?)),
                };
                let ends = [end(one, 1.0)?, end(two, -1.0)?];
                Sides::Both { ends, tapers: [self.value(&one.taper), self.value(&two.taper)] }
            }
            Extent::All { direction } => {
                let reach = self.through(&plane)?;
                match direction {
                    Direction::Positive => Sides::One { end: level(reach), to: false, taper: 0.0 },
                    Direction::Negative => Sides::One { end: level(-reach), to: false, taper: 0.0 },
                    Direction::Both => Sides::Both { ends: [level(reach), level(-reach)], tapers: [0.0; 2] },
                }
            }
        };
        Ok((plane, Reach { from, round, sides, stop }))
    }

    /// What a profile sweeps, in one piece or in one for each side.
    pub(super) fn spans(&self, plane: Frame, reach: &Reach, profile: &Profile) -> Result<Vec<Recipe>> {
        let Some([along, against]) = reach.heights() else { return self.slanting(plane, reach, profile) };
        let upright = |from: f64, to: f64| {
            let laid = [(from.max(to) <= 0.0).then_some(-plane.z), None, None];
            let (profile, ends) = (profile.clone(), Ends { laid, ..self.ends([1, 1], Ways::Old, plane.y) });
            vec![Recipe::Prism { plane, profile, from, to, taper: 0.0, ends }]
        };
        Ok(match reach.sides {
            Sides::One { to, taper, .. } => {
                let up = along >= 0.0;
                let ranks = if taper != 0.0 && !to { [-1, -1] } else { [if up { -1 } else { 1 }, 1] };
                let ends = self.ends(ranks, Ways::Old, plane.y);
                let (plane, profile) = if up { (plane, profile.clone()) } else { backwards(&plane, profile) };
                vec![Recipe::Prism { plane, profile, from: 0.0, to: along.abs(), taper, ends }]
            }
            Sides::Both { tapers, .. } if tapers.iter().all(|t| t.abs() < 1e-12) => upright(against, along),
            Sides::Both { tapers, .. } => self.leaning(plane, profile, [along, -against], tapers)?,
        })
    }

    /// Whether an extrusion can go as far, and lean as much, as it is to.
    pub(super) fn within_reach(&self, e: &Extrude) -> Result<()> {
        let tapers = match &e.extent {
            Extent::Distance { taper, .. } | Extent::Symmetric { taper, .. } | Extent::To { taper, .. } => vec![taper],
            Extent::Sides { one, two } => vec![&one.taper, &two.taper],
            Extent::All { .. } => Vec::new(),
        };
        if tapers.into_iter().any(|t| self.value(t).abs() > FRAC_PI_2 - 1e-6) {
            return Err(ModelError::model("A taper is less than 90 degrees, inwards or outwards."));
        }
        Ok(())
    }

    /// How far it is through everything, whichever way. A mirror or pattern can turn the feature round, so
    /// it is not less one way than the other.
    pub(super) fn through(&self, plane: &Frame) -> Result<f64> {
        let bounds = Bounds::of(self.step.bodies.iter().filter(|b| b.component == self.component).flat_map(|b| {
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
        let ends = |start: &str, end: &str, taper: f64| {
            let rank = if taper.abs() < 1e-12 { 1 } else { -1 };
            Ends {
                start: self.label(start),
                end: self.label(end),
                ranks: [rank; 2],
                ways: Ways::Old,
                up: plane.y,
                laid: [None; 3],
            }
        };
        let prism = |plane, profile: &Profile, from: f64, to: f64, taper: f64, ends| -> Result<Recipe> {
            let profile = profile.grown(from * taper.tan())?;
            Ok(Recipe::Prism { plane, profile, from, to, taper, ends })
        };
        let (low, high) = ((-against).min(along), along.max(-against));
        Ok(if low >= 0.0 || (tapers[0] + tapers[1]).abs() < 1e-12 {
            let mut ends = ends("start", "end", tapers[0]);
            ends.laid[0] = (high <= 0.0).then_some(behind.z);
            vec![prism(plane, profile, low, high, tapers[0], ends)?]
        } else if high <= 0.0 {
            vec![prism(behind, &flipped, -high, -low, tapers[1], ends("end", "start", tapers[1]))?]
        } else {
            // The walls of the two sides are faces of their own. The first outrank the second, as an end that is
            // joined to something passes its rank on.
            let mut first = ends("middle", "end", tapers[0]);
            first.ranks[0] = -1;
            vec![
                prism(plane, profile, 0.0, high, tapers[0], first)?,
                prism(behind, &flipped, 0.0, -low, tapers[1], ends("middle", "start", tapers[1]))?,
            ]
        })
    }
}
