//! Extrusions up to a round face, or up to whatever of a body is over the profile.

use std::f64::consts::PI;
use std::sync::Arc;

use mahito_kernel::{Brep, Ends, Face, Facet, Flat, Frame, Label, Profile, Solid, Stop, Surface, Upto, V3, upto};

use super::spans::{Limit, Reach, Sides};
use super::{Body, ModelError, Recipe, Result, Work, face_pieces};
use crate::doc::{Target, Until};

/// Into how many pieces the way along a round face is divided to look for the face there.
const LOOKS: usize = 64;

/// What an extrusion goes up to that is not a plane.
#[derive(Clone, Debug)]
pub(super) struct Stopping {
    stop: Stop,
    last: bool,
    hint: Option<V3>,
    /// The face it was told by, and whether it has to end on that and nothing else of the body.
    face: Option<(Arc<Body>, usize, bool)>,
}

/// Where a line meets a round surface, as distances from a point.
fn meets(surface: &Surface, p: V3, way: V3) -> Vec<f64> {
    let across = |v: V3, axis: V3| v - axis * v.dot(axis);
    let (a, b, c) = match *surface {
        Surface::Cylinder { o, axis, r } => {
            let (p, d) = (across(p - o, axis), across(way, axis));
            (d.dot(d), p.dot(d), p.dot(p) - r * r)
        }
        Surface::Cone { o, axis, half } => {
            let (p, k) = (p - o, half.cos().powi(2));
            let (h, w) = (p.dot(axis), way.dot(axis));
            (w * w - k, h * w - k * p.dot(way), h * h - k * p.dot(p))
        }
        Surface::Sphere { o, r } => (1.0, (p - o).dot(way), (p - o).dot(p - o) - r * r),
        _ => return Vec::new(),
    };
    let root = b * b - a * c;
    if a.abs() < 1e-12 || root < 0.0 {
        return Vec::new();
    }
    vec![(-b - root.sqrt()) / a, (-b + root.sqrt()) / a]
}

/// Whether a round face goes as far round as a point of its surface is.
fn goes_round_to(body: &Body, f: usize, p: V3) -> bool {
    let brep = body.brep();
    let on = |q: V3| brep.off_face(f, q).is_some_and(|d| d < 1e-6);
    let (o, axis) = match *brep.surface(f) {
        Surface::Cylinder { o, axis, .. } | Surface::Cone { o, axis, .. } => (o, axis),
        // A face that is all of a sphere.
        _ => return true,
    };
    // The tip of a cone is all the way round.
    if (p - o).cross(axis).len() < 1e-6 {
        return true;
    }
    let p = brep.surface(f).project(p);
    let height = |q: V3| (q - o).dot(axis);
    let edges = brep.faces[f].loops.iter().flatten().flat_map(|(e, _)| &brep.edges[*e as usize].points);
    // One that ends in a tip has an edge on one side only.
    let heights = edges.chain([&brep.faces[f].inside]).map(|q| height(*q));
    let (low, high) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), h| (a.min(h), b.max(h)));
    let at = |i: usize| {
        let h = low + (high - low) * i as f64 / LOOKS as f64;
        match brep.surface(f) {
            Surface::Cone { .. } => o + (p - o) * (h / height(p)),
            _ => p + axis * (h - height(p)),
        }
    };
    (0..=LOOKS).map(|i| (i + LOOKS / 2) % (LOOKS + 1)).any(|i| on(at(i)))
}

/// What a face that is all of a sphere bounds, also where that is a hollow in its body.
fn ball(brep: &Brep, f: usize) -> Solid {
    let (solid, face) = (&brep.solid, &brep.solid.faces[brep.faces[f].source as usize]);
    let mut facets: Vec<Facet> = brep.faces[f].facets.iter().map(|&i| solid.facets[i as usize].clone()).collect();
    for facet in &mut facets {
        facet.face = 0;
        if face.flip {
            facet.flat = Flat { n: -facet.flat.n, d: -facet.flat.d };
            facet.loops.iter_mut().for_each(|ring| ring.reverse());
        }
    }
    Solid { points: solid.points.clone(), facets, faces: vec![Face { flip: false, ..face.clone() }] }.compact()
}

/// Points all over the faces of a label, and of those of a skin that begin with it.
fn points_of(solid: &Solid, label: &Label) -> Vec<V3> {
    let own = |l: &Label| l == label || l.strip_prefix(&**label).is_some_and(|rest| rest.starts_with(':'));
    let mut out = Vec::new();
    for facet in solid.facets.iter().filter(|f| own(&solid.faces[f.face as usize].label)) {
        for ring in &facet.loops {
            for i in 0..ring.len() {
                let [a, b] = [i, (i + 1) % ring.len()].map(|i| solid.points[ring[i] as usize]);
                out.extend((0..8).map(|t| a.lerp(b, f64::from(t) / 8.0)));
            }
        }
    }
    out
}

/// Refuses to cut off free-form and elliptical sides with something round.
fn of_plain(profile: &Profile) -> Result<()> {
    let bent = || {
        ModelError::needs_fusion(
            "Extruding a profile with an ellipse or a spline round it up to something that is not flat, or from it,",
        )
    };
    profile.plain().map(|_| ()).ok_or_else(bent)
}

/// The ends of a sweep in one piece.
fn ends_of(recipe: &mut Recipe) -> Option<&mut Ends> {
    match recipe {
        Recipe::Prism { ends, .. } | Recipe::Between { ends, .. } => Some(ends),
        _ => None,
    }
}

impl Work<'_> {
    /// What an extrusion goes up to, if that is not a plane.
    pub(super) fn stop(&self, until: &mut Until) -> Result<Option<Stopping>> {
        let offset = self.value(&until.offset);
        let hint = until.hint.map(V3::from);
        let free = || ModelError::needs_fusion("An extrusion up to an elliptical or a free-form face");
        let skin = |body: Arc<Body>, last| {
            if body.component != self.component {
                return Err(ModelError::needs_fusion("An extrusion up to a body of another component"));
            }
            if offset != 0.0 {
                return Err(ModelError::needs_fusion("An extrusion up to a body with an offset"));
            }
            if body.solid.faces.iter().any(|face| face.surface.is_free_or_oval()) {
                return Err(free());
            }
            Ok(Some(Stopping { stop: Stop::Skin { solid: body.solid.clone() }, last, hint, face: None }))
        };
        match &mut until.what {
            Target::Body(id) => skin(self.body(id)?, until.last),
            // Fusion takes the first surface of a chain also when it is asked for the last.
            Target::Face(face) if until.chained => {
                let (body, f) = self.face(face)?;
                let stop = skin(body.clone(), false)?;
                Ok(stop.map(|stop| Stopping { face: Some((body, f, false)), ..stop }))
            }
            Target::Face(face) => {
                let name = face.face.clone();
                let (body, f) = self.face(face)?;
                let brep = body.brep();
                let surface = brep.surface(f);
                if !surface.is_plane() && face_pieces(brep, f, &name).len() > 1 {
                    return Err(ModelError::needs_fusion("An extrusion up to a side that has come apart since"));
                }
                let stop = match surface {
                    Surface::Plane { .. } => return Ok(None),
                    Surface::Torus { .. } => return Err(ModelError::needs_fusion("An extrusion up to a torus")),
                    Surface::Free(_) | Surface::EllipticalCylinder { .. } => return Err(free()),
                    Surface::Sphere { r, .. } if brep.faces[f].area < 4.0 * PI * r * r * (1.0 - 1e-9) => {
                        return Err(ModelError::needs_fusion("An extrusion up to a part of a sphere"));
                    }
                    // Its own facets, for what is made to meet them.
                    Surface::Sphere { .. } if offset == 0.0 => Stop::Skin { solid: Arc::new(ball(brep, f)) },
                    _ => {
                        let at = brep.faces[f].inside;
                        let out = brep.normal(f, at).dot(surface.normal(at)).signum();
                        let gone = || ModelError::model("With that offset nothing is left of what it goes up to.");
                        Stop::Round { surface: surface.offset(out * offset).ok_or_else(gone)? }
                    }
                };
                Ok(Some(Stopping { stop, last: until.last, hint, face: Some((body, f, true)) }))
            }
            Target::Plane(_) | Target::Vertex(_) => Ok(None),
        }
    }

    /// How far to go to be past something.
    fn far_past(&self, plane: &Frame, reach: &Reach, profile: &Profile, stop: &Stop, way: V3) -> f64 {
        let points = || profile.curves().flat_map(|(c, _)| (0..16).map(|i| plane.at(c.at(f64::from(i) / 16.0))));
        let size = points().map(|p| p.dist(plane.o)).fold(0.0, f64::max);
        let slack = reach.from.map_or(0.0, |from| size / from.n.dot(plane.z).abs() + from.dist(plane.o).abs());
        let far = match stop {
            Stop::Skin { solid } => {
                let ahead = solid.points.iter().map(|p| (*p - plane.o).dot(way));
                ahead.fold(0.0, f64::max)
            }
            Stop::Round { surface } => {
                let r = match surface {
                    Surface::Cylinder { r, .. } | Surface::Sphere { r, .. } => *r,
                    _ => 0.0,
                };
                let roots = points().flat_map(|p| meets(surface, p, way));
                2.0 * roots.fold(0.0, f64::max) + 2.0 * (size + r)
            }
        };
        far + slack + 1.0
    }

    /// What goes one way from where it starts, or from where it ends on the other side, up to something.
    fn one_way(
        &self,
        (plane, reach, profile): (Frame, &Reach, &Profile),
        stop: &Stopping,
        (up, last): (bool, bool),
        other: Option<Limit>,
    ) -> Result<Recipe> {
        let sign = if up { 1.0 } else { -1.0 };
        let run = plane.z * sign;
        let far = Limit::Level(sign * self.far_past(&plane, reach, profile, &stop.stop, run));
        let taper = reach.tapers()[0];
        let sides = match other {
            None => Sides::One { end: far, to: false, taper },
            Some(other) => Sides::Both { ends: if up { [far, other] } else { [other, far] }, tapers: [0.0; 2] },
        };
        let mut parts = self.spans(plane, &Reach { sides, stop: None, ..reach.clone() }, profile)?;
        let mut whole = parts.pop().ok_or_else(|| ModelError::model("There is nothing to extrude."))?;
        let ends = ends_of(&mut whole).ok_or_else(|| ModelError::model("There is nothing to extrude."))?;
        let own = if other.is_some() || reach.from.is_some() || !up { 1 } else { -1 };
        let (own, rank) = if last { (-1, -1) } else { (own, 1) };
        // What goes both ways starts at its lower end.
        let last_is_far = other.is_none() || up;
        let (start, far) = if last_is_far { (&ends.start, &mut ends.end) } else { (&ends.end, &mut ends.start) };
        let (start, end) = (start.clone(), std::mem::replace(far, self.label("far")));
        ends.ranks = [own; 2];
        let how = Upto { run, lean: taper, last, inside: true, start, far: self.label("far"), end, rank };
        Ok(Recipe::Upto { whole: Box::new(whole), stop: stop.stop.clone(), how })
    }

    /// What a recipe makes. None if it is up to something that is not that way.
    fn tried(&self, recipe: &Recipe) -> Result<Option<Solid>> {
        let mut registry = self.model.registry.clone();
        let Recipe::Upto { whole, stop, how } = recipe else { return recipe.build(&mut registry).map(Some) };
        let whole = whole.build(&mut registry)?;
        Ok(upto(&mut registry, &whole, stop, how)?)
    }

    /// Whether what goes up to something ends on the face that was meant: on none of it, or not only on that.
    fn ends_on(&self, solid: &Solid, stop: &Stopping) -> Result<bool> {
        let Some((body, f, only)) = &stop.face else { return Ok(true) };
        if !only {
            // Of a chain that has the picked face on the far side Fusion takes the far side, and nobody knows by what.
            let label = format!("{}:{}", self.label("end"), body.brep().label(*f));
            return match solid.faces.iter().any(|face| *face.label == *label) {
                true => Ok(true),
                false => {
                    Err(ModelError::needs_fusion("An extrusion up to a chain of faces, past which it was picked,"))
                }
            };
        }
        let points = points_of(solid, &self.label("end"));
        let on: Vec<bool> = points.into_iter().map(|p| goes_round_to(body, *f, p)).collect();
        if on.iter().any(|on| *on) && !on.iter().all(|on| *on) {
            return Err(ModelError::model("The face it goes up to does not cover all of its profile."));
        }
        Ok(on.iter().any(|on| *on))
    }

    /// The part of a sweep that is past a round surface, seen from it on one of its sides: from a plane beyond all
    /// there is, or from one it ends at, back to the surface.
    fn back_to(
        &self,
        (plane, profile): (Frame, &Profile),
        stop: &Stop,
        up: bool,
        from: Option<Limit>,
        [start, end]: [&str; 2],
    ) -> Result<Recipe> {
        let sign = if up { 1.0 } else { -1.0 };
        let reach = |sides| Reach { from: None, round: None, sides, stop: None };
        let none = reach(Sides::One { end: Limit::Level(0.0), to: false, taper: 0.0 });
        let far = |up: bool| self.far_past(&plane, &none, profile, stop, plane.z * if up { 1.0 } else { -1.0 });
        let (top, bottom) = (from.unwrap_or(Limit::Level(sign * far(up))), Limit::Level(-sign * far(!up)));
        let ends = if up { [top, bottom] } else { [bottom, top] };
        let mut parts = self.spans(plane, &reach(Sides::Both { ends, tapers: [0.0; 2] }), profile)?;
        let mut whole = parts.pop().ok_or_else(|| ModelError::model("There is nothing to extrude."))?;
        let names = [self.label("far"), self.label(start)];
        if let Some(ends) = ends_of(&mut whole) {
            [ends.start, ends.end] = if up { names } else { [names[1].clone(), names[0].clone()] };
        }
        let how = Upto {
            run: plane.z * -sign,
            lean: 0.0,
            last: false,
            inside: false,
            start: self.label(start),
            far: self.label("far"),
            end: self.label(end),
            rank: 1,
        };
        Ok(Recipe::Upto { whole: Box::new(whole), stop: stop.clone(), how })
    }

    /// What a profile sweeps from its shadow on a round face.
    pub(super) fn off_round(&self, plane: Frame, reach: &Reach, profile: &Profile, start: &Stopping) -> Result<Recipe> {
        of_plain(profile)?;
        let Stop::Round { surface } = &start.stop else {
            return Err(ModelError::needs_fusion("An extrusion from a sphere"));
        };
        if reach.tapers().iter().any(|t| *t != 0.0) {
            return Err(ModelError::model("An extrusion that starts from a round face cannot lean."));
        }
        let sweep = (plane, profile);
        // The side of the face that its profile is on.
        let mut found = None;
        for up in [true, false] {
            let probe = self.back_to(sweep, &start.stop, up, Some(Limit::Level(0.0)), ["start", "end"])?;
            if let Some(solid) = self.tried(&probe)? {
                if !self.ends_on(&solid, start)? {
                    return Err(ModelError::needs_fusion("An extrusion from the far side of a round face"));
                }
                found = Some(up);
                break;
            }
        }
        let missing = || ModelError::model("The face it starts from is not under its profile, nor over it.");
        let up = found.ok_or_else(missing)?;
        let moved = |by: f64| Stop::Round { surface: surface.moved(&Frame { o: plane.z * by, ..Frame::WORLD }) };
        let run = plane.z * if up { 1.0 } else { -1.0 };
        let on = |whole: Recipe, stop: Stop, last: bool, [start, end]: [&str; 2]| Recipe::Upto {
            whole: Box::new(whole),
            stop,
            how: Upto {
                run,
                lean: 0.0,
                last,
                inside: true,
                start: self.label(start),
                far: self.label("beyond"),
                end: self.label(end),
                rank: 1,
            },
        };
        let (a, b, names) = match (reach.sides, &reach.stop) {
            (Sides::One { to: true, .. }, Some(stop)) => {
                let recipe = on(self.far_from(sweep, start, stop, up)?, stop.stop.clone(), stop.last, ["start", "end"]);
                let solid = self.tried(&recipe)?;
                let missing =
                    || ModelError::model("What it goes up to is not on the side of the face its profile is on.");
                return match self.ends_on(&solid.ok_or_else(missing)?, stop)? {
                    true => Ok(recipe),
                    false => Err(ModelError::needs_fusion("An extrusion from a round face up to a part of another")),
                };
            }
            (Sides::One { to: true, end, .. }, None) => {
                return self.back_to(sweep, &start.stop, up, Some(end), ["end", "start"]);
            }
            (Sides::One { end: Limit::Level(d), .. }, _) if d < 0.0 => (d, 0.0, ["end", "start"]),
            (Sides::One { end: Limit::Level(d), .. }, _) => (0.0, d, ["start", "end"]),
            (Sides::Both { ends: [Limit::Level(a), Limit::Level(b)], .. }, _) => (a.min(b), a.max(b), ["start", "end"]),
            _ => return Err(ModelError::needs_fusion("Such an extrusion from a round face")),
        };
        let (near, far, names) = if up { (a, b, names) } else { (b, a, [names[1], names[0]]) };
        let past = b - a + self.far_past(&plane, reach, profile, &start.stop, run);
        let past = Limit::Level(if up { past + a.abs() } else { -past - b.abs() });
        let whole = self.back_to(sweep, &moved(near), up, Some(past), ["beyond", names[0]])?;
        Ok(on(whole, moved(far), true, names))
    }

    /// From a round face to beyond something else.
    fn far_from(&self, sweep: (Frame, &Profile), start: &Stopping, stop: &Stopping, up: bool) -> Result<Recipe> {
        let sign = if up { 1.0 } else { -1.0 };
        let none = Reach {
            from: None,
            round: None,
            sides: Sides::One { end: Limit::Level(0.0), to: false, taper: 0.0 },
            stop: None,
        };
        let past = |stop: &Stop| self.far_past(&sweep.0, &none, sweep.1, stop, sweep.0.z * sign);
        let past = Limit::Level(sign * past(&start.stop).max(past(&stop.stop)));
        self.back_to(sweep, &start.stop, up, Some(past), ["beyond", "start"])
    }

    pub(super) fn up_to(&self, plane: Frame, reach: &Reach, profile: &Profile, stop: &Stopping) -> Result<Recipe> {
        of_plain(profile)?;
        let other = match reach.sides {
            Sides::One { .. } => None,
            Sides::Both { ends: [Limit::Stop, Limit::Stop], .. } => {
                return Err(ModelError::needs_fusion("An extrusion between two things that are not flat"));
            }
            Sides::Both { tapers, .. } if tapers.iter().any(|t| *t != 0.0) => {
                return Err(ModelError::needs_fusion("A taper on two sides, one of them up to something not flat,"));
            }
            Sides::Both { ends: [Limit::Stop, other] | [other, _], .. } => Some(other),
        };
        let sweep = (plane, reach, profile);
        let down = stop.hint.is_some_and(|hint| hint.dot(plane.z) < 0.0);
        let mut found = None;
        'found: for up in [!down, down] {
            // A face that goes round only in part has only one of the two sides of its surface.
            for last in if stop.face.as_ref().is_some_and(|(_, _, only)| *only) {
                vec![stop.last, !stop.last]
            } else {
                vec![stop.last]
            } {
                let recipe = self.one_way(sweep, stop, (up, last), None)?;
                let Some(solid) = self.tried(&recipe)? else { break };
                if self.ends_on(&solid, stop)? {
                    found = Some((recipe, solid, up, last));
                    break 'found;
                }
            }
        }
        let missing = || ModelError::model("What it goes up to is not over its profile, nor under it.");
        let (recipe, solid, up, last) = found.ok_or_else(missing)?;
        let Some(other) = other else { return Ok(recipe) };
        // The first surface is that over the profile, wherever the other end is.
        let rest = Reach { sides: Sides::One { end: other, to: true, taper: 0.0 }, stop: None, ..reach.clone() };
        let mut volume = solid.facet_volume();
        for part in self.spans(plane, &rest, profile)? {
            volume += part.build(&mut self.model.registry.clone())?.facet_volume();
        }
        let recipe = self.one_way(sweep, stop, (up, last), Some(other))?;
        match self.tried(&recipe)? {
            Some(solid) if (solid.facet_volume() - volume).abs() < 1e-7 * volume.max(1.0) => Ok(recipe),
            _ => Err(ModelError::needs_fusion(
                "An extrusion with both ends on one side, or with something between them,",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use mahito_kernel::v2;

    use super::*;

    #[test]
    fn a_line_meets_round_surfaces() {
        let (p, way) = (Frame::WORLD.at(v2(0.5, 0.25)), V3::Z);
        let o = V3::Z * 5.0;
        for surface in [
            Surface::Cylinder { o, axis: V3::Y, r: 2.0 },
            Surface::Sphere { o, r: 2.0 },
            Surface::Cone { o, axis: V3::X, half: 0.7 },
        ] {
            let found = meets(&surface, p, way);
            assert_eq!(found.len(), 2, "{surface:?}");
            assert!(found.iter().all(|t| surface.dist(p + way * *t).abs() < 1e-12), "{surface:?}: {found:?}");
        }
    }
}
