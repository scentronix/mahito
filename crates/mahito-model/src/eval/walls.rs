//! Thin extrusions: walls along an outline instead of what is in it.

use mahito_kernel::build::{Curve, loop_area, strung};
use mahito_kernel::curves::Drawn;
use mahito_kernel::wall::{band, beside, turns};
use mahito_kernel::{Frame, Label, Loop, Profile, V2, V3};

use super::areas::picked;
use super::parting::lean;
use super::spans::{Reach, Sides};
use super::{Model, ModelError, Recipe, Result, Work, backwards};
use crate::doc::{Extent, Extrude, Line, Place, Thin, Wall};
use crate::sketch::Found;

/// What the names of the inner sides of a wall end in, where the outer ones have those of the profile.
const WITHIN: &str = ":within";

/// What those of the two short ends of a wall along open curves are.
const SHORT: [&str; 2] = ["begin", "finish"];

pub(super) fn is_short(label: &str) -> bool {
    label.rsplit(':').next().is_some_and(|name| SHORT.contains(&name))
}

/// The outside of a wall and what is left open inside it.
struct Hollow {
    whole: Vec<Profile>,
    less: Vec<Profile>,
    /// How far each of the two is out of the outline.
    out: [f64; 2],
}

impl Work<'_> {
    /// How far a wall goes into what its outline bounds, and how far out of it.
    fn thickness(&self, wall: &Wall) -> Result<[f64; 2]> {
        let t = self.value(&wall.thickness);
        if t <= 0.0 {
            return Err(ModelError::model("A wall needs a thickness above zero."));
        }
        Ok(match wall.place {
            Place::Inside => [t, 0.0],
            Place::Centre => [t * 0.5, t * 0.5],
            Place::Outside => [0.0, t],
        })
    }

    /// The walls along a profile, swept as far as the extrusion goes.
    pub(super) fn walled(
        &self,
        e: &Extrude,
        thin: &Thin,
        plane: Frame,
        reach: &Reach,
        profile: Profile,
    ) -> Result<Vec<Recipe>> {
        let profile = self.owned(profile, e.joined);
        let mut walls = self.raised(e, thin, plane, reach, &profile)?;
        self.walls_drawn(&mut walls, e, thin, &plane, reach, &profile);
        Ok(walls)
    }

    fn raised(&self, e: &Extrude, thin: &Thin, plane: Frame, reach: &Reach, profile: &Profile) -> Result<Vec<Recipe>> {
        let one = self.thickness(&thin.one)?;
        let tapers = reach.tapers();
        let two = match (&e.extent, &thin.two) {
            (Extent::Sides { .. }, Some(two)) if two.place != thin.one.place => {
                return Err(ModelError::needs_fusion("A thin extrusion with its two walls in different places"));
            }
            (Extent::Sides { .. }, Some(two)) => self.thickness(two)?,
            // Fusion makes the first side only, with a warning.
            (Extent::Sides { .. }, None) => {
                return Err(ModelError::model("A thin extrusion with two sides needs the thickness of both."));
            }
            _ => one,
        };
        let upright = tapers.iter().all(|t| t.abs() < 1e-12);
        let same = one.iter().zip(two).all(|(a, b)| (a - b).abs() < 1e-9);
        if e.open.is_some() {
            if !upright {
                return Err(ModelError::needs_fusion("A taper on a wall along open curves"));
            }
            if !same {
                return Err(ModelError::needs_fusion("A wall along open curves with two thicknesses"));
            }
            // All its round edges run the way its sides were swept.
            return self.upright(plane, reach, vec![profile.clone()], 0);
        }
        if upright && same {
            return self.upright(plane, reach, section(profile, one)?, 1);
        }
        if !upright && reach.from.is_some() {
            return Err(ModelError::needs_fusion("A thin extrusion that leans from a start that slants"));
        }
        // A wall that leans is as thick as it is square to itself, so its sections are thicker.
        let hollows = [(one, tapers[0]), (two, tapers[1])].map(|(wall, t)| hollow(profile, wall.map(|r| r / t.cos())));
        let [above, below] = hollows;
        let (above, below) = (above?, below?);
        let mut out = Vec::new();
        let mut add = |hollow: &Hollow, sweep: &dyn Fn(&Profile) -> Result<Vec<Recipe>>| -> Result<()> {
            let swept = |areas: &[Profile]| areas.iter().map(sweep).collect::<Result<Vec<_>>>();
            let mut sides = [swept(&hollow.whole)?, swept(&hollow.less)?];
            for ((parts, by), within) in sides.iter_mut().zip(hollow.out).zip([false, true]) {
                for i in 0..parts[0].len() {
                    let edge = |by: f64, flip: bool| {
                        if flip { edge(&backwards(&plane, profile).1, by, within) } else { edge(profile, by, within) }
                    };
                    if let Some(whole) = lean(&plane, &parts[0][i], by, &edge)? {
                        parts.truncate(1);
                        parts[0][i] = whole;
                    }
                }
            }
            let [whole, less] = sides;
            for parts in whole {
                for (i, whole) in parts.into_iter().enumerate() {
                    let less = less.iter().map(|parts| parts[i].clone()).collect();
                    out.push(Recipe::Without { whole: Box::new(whole), less });
                }
            }
            Ok(())
        };
        let (Extent::Sides { .. }, Sides::Both { ends, .. }) = (&e.extent, reach.sides) else {
            add(&above, &|profile| self.spans(plane, reach, profile))?;
            return Ok(out);
        };
        if reach.stop.is_some() || reach.round.is_some() {
            return Err(ModelError::needs_fusion(
                "A thin extrusion with two different walls, one at something not flat,",
            ));
        }
        let passed = || ModelError::needs_fusion("A thin extrusion with two different walls that pass its profile");
        let Some([a, b]) = reach.heights().map(|[a, b]| [a, -b]) else {
            for (hollow, end, up, t) in [(&above, ends[0], true, tapers[0]), (&below, ends[1], false, tapers[1])] {
                add(hollow, &|profile| Ok(vec![self.side(plane, reach, profile, end, up, t)?.ok_or_else(passed)?]))?;
            }
            return Ok(out);
        };
        if a < 0.0 || b < 0.0 {
            return Err(passed());
        }
        for (hollow, far, t) in [(&above, [a, 0.0], tapers[0]), (&below, [0.0, b], tapers[1])] {
            if far[0] + far[1] > 0.0 {
                add(hollow, &|profile| {
                    let mut parts = self.leaning(plane, profile, far, [t, t])?;
                    for part in &mut parts {
                        let Recipe::Prism { ends, .. } = part else { continue };
                        // The end they share is neither the start nor the end of it all.
                        let shared = if far[0] > 0.0 || t.abs() > 1e-12 { &mut ends.start } else { &mut ends.end };
                        *shared = self.label("middle");
                        if upright {
                            ends.ranks = [1, 1];
                        }
                    }
                    Ok(parts)
                })?;
            }
        }
        Ok(out)
    }

    /// Walls that do not lean are profiles like others, but for how their edges run.
    fn upright(&self, plane: Frame, reach: &Reach, walls: Vec<Profile>, rank: i32) -> Result<Vec<Recipe>> {
        let mut out = Vec::new();
        for wall in walls {
            for mut part in self.spans(plane, reach, &wall)? {
                if let Recipe::Prism { ends, .. } | Recipe::Between { ends, .. } = &mut part {
                    ends.ranks = [rank; 2];
                }
                out.push(part);
            }
        }
        Ok(out)
    }

    /// The wall along curves that do not close, in the plane of their sketch.
    pub(super) fn wall_along(&self, line: &Line, e: &Extrude) -> Result<(Frame, V3, Vec<Profile>)> {
        let frame = self.feature_frame(&line.sketch)?;
        let thin = e.thin.as_ref().ok_or_else(|| ModelError::model("Curves that do not close need a wall."))?;
        let [within, beyond] = self.thickness(&thin.one)?;
        let sketch = self.model.doc.sketch(&line.sketch);
        let curves = self.model.followed(line)?;
        let (from, to) = (curves[0].0.at(0.0), curves[curves.len() - 1].0.at(1.0));
        let mut closed = curves.clone();
        closed.push((Curve::Line { a: to, b: from }, "".into()));
        let area = loop_area(&Profile::of(vec![closed]).loops[0]);
        let len: f64 = curves.iter().map(|(c, _)| c.len()).sum();
        // With nothing inside, it is the left of the way they were drawn.
        let left = if area.abs() > 1e-9 * len * len {
            area > 0.0
        } else {
            let drawn = |(curve, label): &(Curve, Label)| {
                let id = line.curves.iter().find(|id| **label == *format!("{}.{id}", line.sketch))?;
                let own = sketch.map(|s| Some(s.geometry(s.curve(id)?)))??;
                matches!(curve, Curve::Line { .. }).then(|| own.at(0.0).dist(curve.at(0.0)) < 1e-6)
            };
            let ways: Vec<_> = curves.iter().map(drawn).collect();
            match ways[0] {
                Some(along) if ways.iter().all(|way| *way == Some(along)) => along,
                _ => {
                    return Err(ModelError::needs_fusion(
                        "A wall along curves with no inside, drawn in several directions,",
                    ));
                }
            }
        };
        let [l, r] = if left { [within, beyond] } else { [beyond, within] };
        Ok((frame, frame.y, vec![band(&strung(curves), l, r, SHORT.map(Into::into), &WITHIN.into())?]))
    }
}

impl Model {
    /// The curves of an open profile, in the order they follow on each other.
    fn followed(&self, line: &Line) -> Result<Loop<Curve>> {
        let sketch = self.doc.sketch(&line.sketch);
        let lost = |id: &String| ModelError::new("LOST_REFERENCE", format!("The curve '{id}' is not in its sketch."));
        let curves = line.curves.iter().map(|id| {
            let Drawn::Plain(curve) = sketch.and_then(|s| Some(s.geometry(s.curve(id)?))).ok_or_else(|| lost(id))?
            else {
                return Err(ModelError::needs_fusion("A wall along an ellipse or a spline"));
            };
            Ok((curve, format!("{}.{id}", line.sketch).as_str().into()))
        });
        chained(curves.collect::<Result<Loop<Curve>>>()?)
    }

    /// An open profile, as something that a sketch has.
    pub fn open_profile(&self, line: &Line) -> Result<Found> {
        self.followed(line).map(Found::along)
    }
}

/// Curves in the order they follow on each other, all in the same direction.
fn chained(mut left: Loop<Curve>) -> Result<Loop<Curve>> {
    let near = |p: V2, q: V2| p.dist(q) < 2e-6;
    let broken = || ModelError::model("The curves of an open profile have to follow on each other, without a fork.");
    if left.is_empty() {
        return Err(broken());
    }
    let mut out = vec![left.remove(0)];
    while !left.is_empty() {
        let (first, last) = (out[0].0.at(0.0), out[out.len() - 1].0.at(1.0));
        let touching = |(curve, _): &(Curve, _), p: V2| near(curve.at(0.0), p) || near(curve.at(1.0), p);
        if let Some(i) = left.iter().position(|c| touching(c, last)) {
            let (curve, label) = left.remove(i);
            out.push((if near(curve.at(0.0), last) { curve } else { curve.reversed() }, label));
        } else if let Some(i) = left.iter().position(|c| touching(c, first)) {
            let (curve, label) = left.remove(i);
            out.insert(0, (if near(curve.at(1.0), first) { curve } else { curve.reversed() }, label));
        } else {
            return Err(broken());
        }
    }
    if near(out[0].0.at(0.0), out[out.len() - 1].0.at(1.0)) {
        return Err(ModelError::model("Those curves close, so they bound a profile. Use that."));
    }
    Ok(out)
}

/// The curves of a profile so far out of it. They can cross themselves.
fn edge(profile: &Profile, by: f64, within: bool) -> Result<Vec<Loop<Curve>>> {
    let bent = || ModelError::needs_fusion("A thin extrusion along an ellipse or a spline");
    let one = |l: &Loop<Curve>| if by == 0.0 { Ok(l.clone()) } else { Ok(beside(l, by, true)?) };
    let mut moved = profile.plain().ok_or_else(bent)?.iter().map(one).collect::<Result<Vec<_>>>()?;
    if within {
        for (_, label) in moved.iter_mut().flatten() {
            *label = format!("{label}{WITHIN}").as_str().into();
        }
    }
    Ok(moved)
}

/// The two sides of a wall that goes so far into a profile and so far out of it.
fn sides(profile: &Profile, [within, beyond]: [f64; 2]) -> Result<[Vec<Loop<Curve>>; 2]> {
    Ok([edge(profile, beyond, false)?, edge(profile, -within, true)?])
}

/// What such curves bound.
pub(super) fn bounded(loops: &[Loop<Curve>]) -> Result<Vec<Vec<Loop<Curve>>>> {
    picked(loops.iter().flatten(), |p| turns(loops, p) > 0)
}

fn filled(areas: Vec<Vec<Loop<Curve>>>) -> Vec<Profile> {
    areas.into_iter().map(Profile::of).collect()
}

fn left_open(inner: &[Loop<Curve>]) -> Result<Vec<Profile>> {
    let less = bounded(inner)?;
    if less.is_empty() {
        return Err(ModelError::model("The wall is so thick that nothing is left open inside it."));
    }
    Ok(filled(less))
}

fn hollow(profile: &Profile, wall: [f64; 2]) -> Result<Hollow> {
    let [outer, inner] = sides(profile, wall)?;
    Ok(Hollow { whole: filled(bounded(&outer)?), less: left_open(&inner)?, out: [wall[1], -wall[0]] })
}

/// The section of a wall.
fn section(profile: &Profile, wall: [f64; 2]) -> Result<Vec<Profile>> {
    let [outer, inner] = sides(profile, wall)?;
    left_open(&inner)?;
    let walls = picked(outer.iter().chain(&inner).flatten(), |p| turns(&outer, p) > 0 && turns(&inner, p) <= 0)?;
    Ok(filled(walls))
}
