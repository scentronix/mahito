//! Which way the edges of an extrusion run in Fusion, where that is known: see `docs/design.md`.

use mahito_kernel::build::Curve;
use mahito_kernel::curves::Stretch;
use mahito_kernel::{Ends, Frame, Label, Profile, Run, V3, Ways};

use super::spans::{Limit, Reach, Sides};
use super::{Recipe, Result, Work, backwards};
use crate::doc::{Extrude, Line, Place, Start, Thin};

/// The ends of what a recipe sweeps, and the way it goes.
fn sweep(part: &mut Recipe) -> Option<(&mut Ends, V3)> {
    match part {
        Recipe::Prism { plane, ends, .. } => Some((ends, plane.z)),
        Recipe::Between { up, ends, .. } => Some((ends, *up)),
        Recipe::Upto { whole, .. } | Recipe::Without { whole, .. } => sweep(whole),
        _ => None,
    }
}

/// Whether a side goes the way of its outline if an arc goes round to the left and a line against it.
fn leftward(curve: &Stretch) -> bool {
    matches!(curve.plain(), Some(Curve::Arc { sweep, .. }) if sweep > 0.0)
}

impl Work<'_> {
    /// What a profile sweeps, with its edges as Fusion has them. All those of an older document run by the ranks.
    pub(super) fn drawn(&mut self, e: &Extrude, plane: Frame, reach: &Reach, profile: &Profile) -> Result<Vec<Recipe>> {
        let mut parts = self.spans(plane, reach, profile)?;
        if !e.forward {
            return Ok(parts);
        }
        let upright = reach.tapers().iter().all(|t| t.abs() < 1e-12);
        let runs = |way: V3, end: &str| match e.faces.is_empty() {
            true => self.settled(&e.profiles, &plane, profile, way.dot(plane.z) > 0.0, end),
            false => Vec::new(),
        };
        // Those of some loops, all the same way round an end, also where a taper has a rule of its own for holes.
        let round = |loops: usize, end: &Label, left: bool| {
            let curves = profile.loops.iter().skip(loops).flatten();
            let run =
                |(_, side): &(Stretch, Label)| Run { side: side.clone(), end: end.clone(), left, shared: loops > 0 };
            curves.map(run).collect::<Vec<Run>>()
        };
        match (&reach.sides, &mut parts[..]) {
            (Sides::One { taper, .. }, parts) => {
                for (ends, way) in parts.iter_mut().filter_map(sweep) {
                    let on = matches!(e.start, Some(Start::On(_)));
                    ends.ways =
                        Ways::Settled(if on { round(0, &self.label("start"), true) } else { runs(way, "start") });
                }
                self.otherwise |= *taper != 0.0 && profile.loops.len() > 1;
            }
            // The edges the two sides share are in the plane of the sketch, and run as those of the first do there.
            (Sides::Both { .. }, [first, second]) => {
                if let (Some((first, way)), Some((second, _))) = (sweep(first), sweep(second)) {
                    let middle = self.label("middle");
                    let mut shared = runs(way, "middle");
                    shared.retain(|run| profile.loops[0].iter().any(|(_, side)| *side == run.side));
                    shared.iter_mut().for_each(|run| run.shared = true);
                    // A hole without a taper of its own runs as in any other extrusion.
                    shared.extend(round(1, &middle, reach.tapers()[0].abs() > 1e-12));
                    (first.ways, second.ways) = (Ways::Settled(shared), Ways::RANKS);
                }
            }
            // With both ends on one side of the start each runs round the way it is gone to from there.
            (&Sides::Both { ends: [Limit::Level(one), Limit::Level(two)], .. }, [part]) if one * two > 0.0 => {
                let Recipe::Prism { plane, profile, from, to, ends, .. } = part else { return Ok(parts) };
                if !upright {
                    ends.ways = Ways::Settled(round(1, &ends.start, false));
                    return Ok(parts);
                }
                ends.ranks = [-1, 1];
                if one < 0.0 {
                    (*plane, *profile) = backwards(plane, profile);
                    (*from, *to) = (-to.max(*from), -to.min(*from));
                    std::mem::swap(&mut ends.start, &mut ends.end);
                }
                self.otherwise = true;
            }
            (Sides::Both { .. }, parts) => {
                parts.iter_mut().filter_map(sweep).for_each(|(ends, _)| ends.ways = Ways::RANKS);
            }
        }
        Ok(parts)
    }

    /// The same for walls along `profile`, or if that is not closed for one that is it.
    pub(super) fn walls_drawn(
        &self,
        walls: &mut [Recipe],
        e: &Extrude,
        thin: &Thin,
        plane: &Frame,
        reach: &Reach,
        profile: &Profile,
    ) {
        if !e.forward || !e.faces.is_empty() || matches!(e.start, Some(Start::On(_))) {
            return;
        }
        let one_way = matches!(reach.sides, Sides::One { .. });
        let leans = reach.tapers().iter().any(|t| *t != 0.0);
        let names = ["start", "end"].map(|end| self.label(end));
        for (ends, way) in walls.iter_mut().filter_map(sweep) {
            if !names.contains(&ends.start) || !names.contains(&ends.end) {
                continue; // Of two different walls it is not known.
            }
            let up = way.dot(plane.z) > 0.0;
            let run = |end: usize, side: &Label, along: bool| Run {
                side: side.clone(),
                end: names[end].clone(),
                left: along == (up == (end == 1)),
                shared: false,
            };
            let mut runs = Vec::new();
            if one_way && (e.open.is_some() || thin.one.place == Place::Inside) {
                runs = self.settled(&e.profiles, plane, profile, up, "start");
            }
            if let Some(line) = &e.open {
                // The far side of it has the names of the same curves, the other way.
                let drawn = |side: &Label| runs.iter().find(|run| run.side == *side).map(|run| run.left);
                let band = &profile.loops[0];
                let half = band.len() / 2;
                let Some(along) = self.along_chain(line, &band[..half - 1]) else { continue };
                let mut told = Vec::new();
                for (i, (curve, side)) in band.iter().enumerate() {
                    let back = i >= half - 1 && i + 1 < band.len();
                    let chain = back != along;
                    let short = i + 1 == half || i + 1 == band.len();
                    // Nobody looked at an arc that goes to the right along the others.
                    if short || matches!(curve.plain(), Some(Curve::Line { .. })) || leftward(curve) == chain {
                        told.push(run(1, side, chain));
                    }
                    if short || !one_way {
                        told.push(run(0, side, chain));
                    } else if let Some(left) = drawn(&band[if back { band.len() - 2 - i } else { i }].1) {
                        told.push(Run { left: left != back, ..run(0, side, chain) });
                    }
                }
                runs = told;
            } else if thin.one.place != Place::Inside {
                for (i, (curve, side)) in
                    profile.loops.iter().enumerate().flat_map(|(i, l)| l.iter().map(move |c| (i, c)))
                {
                    if one_way {
                        runs.push(run(0, side, i > 0 || leftward(curve)));
                    }
                    if i == 0 && up && !leans && reach.heights().is_some() {
                        runs.push(run(1, side, leftward(curve)));
                    }
                }
            }
            ends.ways = Ways::Settled(runs);
        }
    }

    /// Whether these sides of a wall, in the order they follow on each other, go the way Fusion does along them: from
    /// the first curve that was picked to the second. Along only one it is the way that was drawn.
    fn along_chain(&self, line: &Line, sides: &[(Stretch, Label)]) -> Option<bool> {
        let at = |id: &String| {
            let name = format!("{}.{id}", line.sketch);
            sides.iter().position(|(_, side)| side.rsplit(':').next().is_some_and(|l| l.split('+').any(|l| l == name)))
        };
        let first = at(line.curves.first()?)?;
        match line.curves.iter().find_map(|id| at(id).filter(|i| *i != first)) {
            Some(next) => Some(first < next),
            None => {
                let own =
                    self.model.doc.sketch(&line.sketch).and_then(|s| Some(s.geometry(s.curve(&line.curves[0])?)))?;
                let (Curve::Line { a, b }, Curve::Line { a: p, b: q }) = (sides[0].0.plain()?, own.plain()?) else {
                    return None;
                };
                Some((b - a).dot(q - p) > 0.0)
            }
        }
    }
}
