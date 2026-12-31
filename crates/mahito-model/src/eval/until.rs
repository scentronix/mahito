//! Extrusions that start from a plane or a flat face, or go up to one or to a vertex.

use mahito_kernel::between::extremes;
use mahito_kernel::build::{Curve, profile_contains};
use mahito_kernel::curves::Stretch;
use mahito_kernel::{EdgeCurve, Ends, Flat, Frame, Profile, V2, V3, Ways, v2};

use super::datum::corner;
use super::spans::{Limit, Reach, Sides};
use super::{ModelError, Recipe, Result, Work};
use crate::doc::{Extent, Target, Until};

/// How far something may be on the other side of a plane that it only touches.
const TOUCH: f64 = 1e-7;

/// How high a plane is over another, where a direction meets both.
pub(super) fn over(plane: &Frame, flat: &Flat, p: V2) -> f64 {
    -flat.dist(plane.at(p)) / flat.n.dot(plane.z)
}

/// The least and the most that one plane is over another, over a profile.
fn gap(plane: &Frame, profile: &Profile, low: &Flat, high: &Flat) -> Result<[f64; 2]> {
    let height = |p: V2| over(plane, high, p) - over(plane, low, p);
    if low.n.cross(high.n).len() < 1e-9 {
        return Ok([height(V2::default()); 2]);
    }
    let bent = || {
        ModelError::needs_fusion(
            "Extruding a profile with an ellipse or a spline round it up to something that slants, or from it,",
        )
    };
    let loops = profile.plain().ok_or_else(bent)?;
    let c = height(V2::default());
    Ok(extremes(&loops, v2(height(v2(1.0, 0.0)) - c, height(v2(0.0, 1.0)) - c), c))
}

pub(super) fn on_both_sides() -> ModelError {
    ModelError::needs_fusion("An extrusion of profiles on both sides of what it goes up to")
}

fn moved(flat: &Flat, by: V3) -> Flat {
    Flat { d: flat.d + flat.n.dot(by), ..*flat }
}

impl Work<'_> {
    /// The plane of a construction plane or a flat face.
    pub(super) fn plane_of(&self, what: &mut Target, round: &str) -> Result<Flat> {
        match what {
            Target::Plane(plane) => {
                let frame = self.plane(plane)?;
                Ok(Flat::through(frame.o, frame.z))
            }
            Target::Face(face) => {
                let (body, f) = self.face(face)?;
                let brep = body.brep();
                if !brep.surface(f).is_plane() {
                    return Err(ModelError::needs_fusion(round));
                }
                Ok(Flat::through(brep.faces[f].inside, brep.normal(f, brep.faces[f].inside)))
            }
            Target::Vertex(_) | Target::Body(_) => Err(ModelError::model("That is not a plane or a face.")),
        }
    }

    /// The plane that something means for a profile, and the same without its offset.
    fn flat_of(&self, until: &mut Until, home: &Frame) -> Result<[Flat; 2]> {
        let offset = self.value(&until.offset);
        let flat = match &mut until.what {
            Target::Vertex(vertex) => Flat::through(corner(self.own(), vertex)?, home.z),
            other => self.plane_of(other, "An extrusion from a round face")?,
        };
        if flat.n.dot(home.z).abs() < 1e-9 {
            return Err(ModelError::model("What it goes up to or starts from is square to the plane of its profile."));
        }
        Ok([moved(&flat, flat.n * offset), flat])
    }

    /// The profile's plane where it starts from something, and the plane it starts from if that slants.
    pub(super) fn start_on(&self, until: &mut Until, home: Frame) -> Result<(Frame, Option<Flat>)> {
        let [start, own] = self.flat_of(until, &home)?;
        if own.n.cross(home.z).len() < 1e-9 {
            return Ok((Frame { o: home.o + home.z * over(&home, &start, V2::default()), ..home }, None));
        }
        if self.value(&until.offset) != 0.0 {
            return Err(ModelError::needs_fusion("A start at an offset from a plane that slants"));
        }
        Ok((home, Some(start)))
    }

    /// Where an extrusion up to something ends. Heights are over `plane`, where its profile counts from.
    pub(super) fn limit(&self, until: &mut Until, home: &Frame, plane: &Frame, slants: bool) -> Result<Limit> {
        let [end, own] = self.flat_of(until, home)?;
        if own.n.cross(home.z).len() > 1e-9 {
            return Ok(Limit::Flat(end));
        }
        if over(home, &own, V2::default()).abs() < TOUCH {
            return Err(ModelError::model("What it goes up to is in the plane of its profile."));
        }
        Ok(if slants { Limit::Flat(end) } else { Limit::Level(over(plane, &end, V2::default())) })
    }

    /// Refuses profiles on both sides of a plane they go up to, seen from where they start. Fusion makes one of
    /// them, with a warning.
    pub(super) fn beside(&self, extent: &Extent, swept: &[(Frame, Option<Flat>, &Profile)]) -> Result<()> {
        for until in extent.untils() {
            if self.stop(&mut until.clone())?.is_some() {
                continue;
            }
            let mut ways = Vec::new();
            for (plane, from, profile) in swept {
                let [end, _] = self.flat_of(&mut until.clone(), plane)?;
                let start = from.unwrap_or_else(|| Flat::through(plane.o, plane.z));
                let [low, high] = gap(plane, profile, &start, &end)?;
                ways.push(low + high > 0.0);
            }
            if ways.iter().any(|up| *up != ways[0]) {
                return Err(on_both_sides());
            }
        }
        Ok(())
    }

    /// Refuses a face to go up to whose plane Fusion does not take: one with a straight pocket or boss in it over
    /// the profile. It takes some of those, and nobody knows by what.
    pub(super) fn unbroken(&self, extent: &Extent, plane: &Frame, profile: &Profile) -> Result<()> {
        for until in extent.untils() {
            let (Target::Face(face), false) = (&until.what, until.chained) else { continue };
            let (body, f) = self.face(&mut face.clone())?;
            let brep = body.brep();
            if !brep.surface(f).is_plane() {
                continue;
            }
            for inner in brep.faces[f].loops.iter().skip(1) {
                let edges = || inner.iter().map(|(e, _)| &brep.edges[*e as usize]);
                if edges().all(|edge| !matches!(edge.curve, EdgeCurve::Line)) {
                    continue;
                }
                let sides =
                    edges().flat_map(|edge| edge.points.windows(2)).map(|w| [w[0], w[1]].map(|p| plane.flat(p)));
                let sides: Vec<_> = sides.map(|[a, b]| (Curve::Line { a, b }, "".into())).collect();
                let along = |c: &Stretch| {
                    let n = if c.plain().is_some() { 16 } else { 64 };
                    (0..n).map(|i| c.at(c.from + (c.to - c.from) * f64::from(i) / f64::from(n))).collect::<Vec<_>>()
                };
                let within = |p: &V2, shape: &Profile| profile_contains(shape, *p);
                let hole = Profile::new(vec![sides]);
                if hole.curves().flat_map(|(c, _)| along(c)).any(|p| within(&p, profile))
                    || profile.curves().flat_map(|(c, _)| along(c)).any(|p| within(&p, &hole))
                {
                    return Err(ModelError::needs_fusion(
                        "Going up to a face with a straight-sided pocket, hole or boss over the profile, unlike to a \
                         construction plane on that face,",
                    ));
                }
            }
        }
        Ok(())
    }

    fn flat_at(&self, plane: &Frame, reach: &Reach, limit: Limit) -> Flat {
        match limit {
            Limit::Flat(flat) => flat,
            Limit::Stop => unreachable!("what is not flat is gone up to by `up_to`"),
            Limit::Level(d) => moved(&reach.from.unwrap_or_else(|| Flat::through(plane.o, plane.z)), plane.z * d),
        }
    }

    /// The profile where its walls lean from: its own plane, or its shadow in a plane that slants.
    fn leaning_from(&self, plane: Frame, reach: &Reach, profile: &Profile) -> (Frame, Profile) {
        let Some(from) = reach.from else { return (plane, profile.clone()) };
        let o = plane.o + plane.z * over(&plane, &from, V2::default());
        let up = from.n * from.n.dot(plane.z).signum();
        let slope = Frame::new(o, up, plane.x - up * plane.x.dot(up));
        (slope, profile.mapped(|p| slope.flat(plane.at(p) + plane.z * over(&plane, &from, p)), false))
    }

    /// The part of an extrusion on one side of where it starts. None if it ends on the other.
    pub(super) fn side(
        &self,
        plane: Frame,
        reach: &Reach,
        profile: &Profile,
        end: Limit,
        up: bool,
        taper: f64,
    ) -> Result<Option<Recipe>> {
        let (start, end) = (self.flat_at(&plane, reach, Limit::Level(0.0)), self.flat_at(&plane, reach, end));
        let upright = taper.abs() < 1e-12;
        let ranks = if upright { [1, 1] } else { [-1, -1] };
        let [low, high] = gap(&plane, profile, &start, &end)?;
        if if up { low < -TOUCH || high < TOUCH } else { high > TOUCH || low > -TOUCH } {
            return Ok(None);
        }
        let (run, y) = (plane.z, plane.y);
        let (plane, profile) =
            if upright { (plane, profile.clone()) } else { self.leaning_from(plane, reach, profile) };
        let unknown = [!upright && (!up || reach.from.is_some()), false, false];
        let ends = |start, end| Ends {
            start: self.label(start),
            end: self.label(end),
            ranks,
            ways: Ways::Old,
            up: y,
            unknown,
        };
        Ok(Some(if up {
            let ends = ends("middle", "end");
            Recipe::Between { plane, run, up: run, profile, taper, base: start, top: end, ends }
        } else {
            let ends = ends("start", "middle");
            Recipe::Between { plane, run, up: -run, profile, taper: -taper, base: end, top: start, ends }
        }))
    }

    /// What a profile sweeps where an end or the start slants.
    pub(super) fn slanting(&self, plane: Frame, reach: &Reach, profile: &Profile) -> Result<Vec<Recipe>> {
        if let Some(start) = &reach.round {
            return Ok(vec![self.off_round(plane, reach, profile, start)?]);
        }
        if let Some(stop) = &reach.stop {
            return Ok(vec![self.up_to(plane, reach, profile, stop)?]);
        }
        let start = self.flat_at(&plane, reach, Limit::Level(0.0));
        let (run, y) = (plane.z, plane.y);
        // Whether something is over the start, or under it.
        let above = |end: &Flat| {
            let [low, high] = gap(&plane, profile, &start, end)?;
            if low > -TOUCH {
                Ok(true)
            } else if high < TOUCH {
                Ok(false)
            } else {
                Err(ModelError::needs_fusion("An extrusion up to something that cuts through where it starts"))
            }
        };
        if reach.from.is_some() {
            let [low, high] = gap(&plane, profile, &Flat::through(plane.o, plane.z), &start)?;
            if low < -TOUCH && high > TOUCH {
                return Err(ModelError::needs_fusion("A start that cuts through the profile"));
            }
        }
        match reach.sides {
            Sides::One { end, to, taper } => {
                let end = self.flat_at(&plane, reach, end);
                let up = above(&end)?;
                let own = if reach.from.is_some() {
                    1
                } else if up || (taper != 0.0 && !to) {
                    -1
                } else {
                    1
                };
                let ranks = [own, if taper != 0.0 && !to { -1 } else { 1 }];
                let (plane, profile) =
                    if taper == 0.0 { (plane, profile.clone()) } else { self.leaning_from(plane, reach, profile) };
                let sides = [taper != 0.0 && reach.from.is_some(), false, false];
                let ends = Ends { unknown: sides, ..self.ends(ranks, Ways::Old, y) };
                Ok(vec![if up {
                    Recipe::Between { plane, run, up: run, profile, taper, base: start, top: end, ends }
                } else {
                    let ends = Ends { start: ends.end, end: ends.start, ranks: [ranks[1], ranks[0]], ..ends };
                    Recipe::Between { plane, run, up: -run, profile, taper: -taper, base: end, top: start, ends }
                }])
            }
            Sides::Both { ends, tapers } => {
                let flats = ends.map(|end| self.flat_at(&plane, reach, end));
                let up = [above(&flats[0])?, above(&flats[1])?];
                let upright = tapers.iter().all(|t| t.abs() < 1e-12);
                if up[0] != up[1] && !upright && (tapers[0] + tapers[1]).abs() > 1e-12 {
                    // The walls of the two sides are faces of their own. The first outrank the second, see `leaning`.
                    let [high, low] = if up[0] { ends } else { [ends[1], ends[0]] };
                    let sides = [(high, true, tapers[0]), (low, false, tapers[1])];
                    let made = sides.map(|(end, up, taper)| self.side(plane, reach, profile, end, up, taper));
                    let mut made = made.into_iter().filter_map(Result::transpose).collect::<Result<Vec<_>>>()?;
                    if let [Recipe::Between { ends, .. }, _] = &mut made[..] {
                        ends.ranks[0] = -1;
                    }
                    return Ok(made);
                }
                let [low, high] = gap(&plane, profile, &flats[1], &flats[0])?;
                let (base, top) = if low + high > 0.0 { (flats[1], flats[0]) } else { (flats[0], flats[1]) };
                // Over the start it leans as the first side does, and under it as the second.
                let taper = if upright {
                    0.0
                } else if up[0] || up[1] {
                    tapers[0]
                } else {
                    -tapers[1]
                };
                let (plane, profile) =
                    if upright { (plane, profile.clone()) } else { self.leaning_from(plane, reach, profile) };
                // Which way the walls against the normal count as extruded is not known.
                let sides = [!upright && (reach.from.is_some() || !(up[0] || up[1])), false, false];
                let ends = Ends { unknown: sides, ..self.ends(if upright { [1, 1] } else { [-1, -1] }, Ways::Old, y) };
                Ok(vec![Recipe::Between { plane, run, up: run, profile, taper, base, top, ends }])
            }
        }
    }
}
