//! Patterns along a path: where each copy goes, and how it is turned there.

use mahito_kernel::along::Spot;

use super::*;
use crate::doc::PathPattern;

/// Points and directions that differ less than this are the same.
const NEAR: f64 = 1e-6;

fn unknown(why: &str) -> ModelError {
    ModelError::needs_fusion(&format!("A pattern along a path {why}"))
}

impl Work<'_> {
    pub(super) fn path_pattern(&mut self, p: &mut PathPattern) -> Result<()> {
        let path = self.path_as_drawn(&mut p.path)?;
        let (n, distance) = (whole(self.value(&p.count), 0)?, self.value(&p.distance));
        if distance < 0.0 {
            return Err(ModelError::model("The distance of a pattern along a path cannot be below zero."));
        }
        // One of it is the original, wherever the path goes.
        if n < 2 {
            return self.repeat(&p.what, Vec::new());
        }
        let turns = p.turned && !path.is_straight();
        if turns && matches!(p.what, Repeated::Occurrences(_)) {
            return Err(unknown("that turns, of parts"));
        }
        // From wherever its middle may be it has to come to the same.
        let mut starts = self.middles(&p.what)?.into_iter().map(|middle| start(&path, middle, turns));
        let first = starts.next().ok_or_else(|| unknown("of nothing"))??;
        for other in starts {
            if !first.same(&other?) {
                return Err(unknown(
                    "that begins elsewhere depending on what Fusion takes for the middle of what is repeated",
                ));
            }
        }
        let Start { along: begin, turning } = first;
        // To both sides each has half of them, and the whole length is that of one side.
        let sides = if p.symmetric { 2.0 } else { 1.0 };
        let step = if p.whole { distance * sides / f64::from(n - 1) } else { distance };
        // The first goes back from where the path begins, the next one on, and so forth.
        let place = |k: i64| match k {
            _ if !p.symmetric => k,
            _ if k % 2 == 1 => -(k + 1) / 2,
            _ => k / 2,
        };
        let from = path.spot(begin).at;
        let mut moves = Vec::new();
        for k in (1..i64::from(n)).map(place) {
            let along = begin + step * k as f64;
            if turning.is_some() && path.is_round_again(along) {
                return Err(unknown("that goes all the way round a closed one and turns on its first corner"));
            }
            let Spot { at, heading } = path.spot(along);
            let by = Frame::translation(at - from);
            // Turned about where the path is nearest to it, and not where it begins, and then moved.
            let by = turning.map_or(by, |(was, normal)| {
                let angle = normal.dot(was.heading.cross(heading)).atan2(was.heading.dot(heading));
                by.then(&Frame::rotation(was.at, normal, angle))
            });
            moves.push(([k, 0], by));
        }
        self.repeat(&p.what, moves)
    }

    /// A curve of a path in the direction that it has in Fusion, if that is known. Arcs are drawn counterclockwise
    /// there, but for those of a file.
    pub(super) fn leg_as_drawn(&self, r: &mut PathRef, leg: Leg) -> Result<Option<Leg>> {
        Ok(match (r, leg) {
            (PathRef::Edge(edge), _) => {
                let ((body, e), [a, b]) = (self.edge(edge)?, leg.ends());
                let maker = self.model.doc.feature(made_in(&edge_names(body.brep(), e)[0]));
                // Those of what an older Mahito made can run the other way there.
                let known = maker.is_some_and(|f| f.what.is_forward())
                    && !self.model.was_unfolded(&body.solid)
                    && self.edge_way(body.brep(), e, (b - a).unit()).is_some();
                known.then_some(leg)
            }
            (PathRef::Curve([sketch, id]), Leg::Arc { z, .. }) => {
                let drawn = self.model.doc.sketch(sketch).and_then(|s| s.curve(id));
                let right = drawn.is_some_and(|curve| curve.turned);
                Some(if (z.dot(self.feature_frame(sketch)?.z) < 0.0) == right { leg } else { leg.reversed() })
            }
            _ => Some(leg),
        })
    }

    /// The path in the direction that it has in Fusion. That is how its curves are drawn, if each goes on from where
    /// another ends.
    fn path_as_drawn(&self, refs: &mut [PathRef]) -> Result<Path> {
        let (mut legs, alone) = (Vec::new(), refs.len() == 1);
        for r in refs {
            let leg = self.leg(r)?;
            legs.push(match (r, leg) {
                (PathRef::Edge(_), Leg::Arc { .. }) => return Err(unknown("that is a round edge")),
                (PathRef::Edge(_), _) if !alone => return Err(unknown("of several edges")),
                (r, leg) => self.leg_as_drawn(r, leg)?.ok_or_else(|| {
                    ModelError::new(
                        "NEEDS_FUSION",
                        "Mahito does not know which way this edge runs in Fusion. Have the path be a line of a sketch.",
                    )
                })?,
            });
        }
        let after = |a: &Leg, b: &Leg| a.ends()[1].dist(b.ends()[0]) < NEAR;
        // Round a closed path the curve it was given comes last, and it begins with that.
        let first = legs.iter().position(|leg| !legs.iter().any(|other| after(other, leg)));
        let first = first.unwrap_or(legs.len() - 1);
        let mut order = vec![legs.swap_remove(first)];
        while !legs.is_empty() {
            let next = legs.iter().position(|leg| after(&order[order.len() - 1], leg));
            let next = next.ok_or_else(|| unknown("whose curves are not each drawn on from where another ends"))?;
            order.push(legs.swap_remove(next));
        }
        Ok(Path::new(order.into_iter().map(|leg| (leg, "path".into())).collect())?)
    }

    /// A closed path in the direction that a sweep goes round it in Fusion: that of its first curve, or of two curves
    /// of which one goes on from the other the other way. A curve of which that is not known runs as it does here,
    /// unless it has to be `known`.
    pub(super) fn path_onward(&self, refs: &mut [PathRef], known: bool) -> Result<Path> {
        let mut curves = self.legs(refs)?;
        let telling = if curves.len() == 2 { 2 } else { 1 };
        for (r, (leg, _)) in refs.iter_mut().zip(&mut curves).take(telling) {
            *leg = self.leg_as_drawn(r, *leg)?.or((!known).then_some(*leg)).ok_or_else(|| {
                ModelError::new(
                    "NEEDS_FUSION",
                    "Mahito does not know which way Fusion goes round this path. Have its first curve be one of a sketch.",
                )
            })?;
        }
        if let [(one, _), (two, _)] = &curves[..]
            && one.ends()[1].dist(two.ends()[0]) < NEAR
        {
            curves = curves.into_iter().rev().map(|(leg, name)| (leg.reversed(), name)).collect();
        }
        Ok(Path::new(curves)?)
    }

    /// Where the middle can be of the box round all that is repeated.
    fn middles(&self, what: &Repeated) -> Result<Vec<V3>> {
        let (mut boxes, mut loose) = (Vec::new(), Vec::new());
        match what {
            Repeated::Bodies(ids) => {
                for id in ids {
                    boxes.push(self.body(id)?.brep().bounds);
                }
            }
            // The whole of what a feature adds or takes away counts, also where there is no material. How far that
            // reaches when it goes through everything is not known.
            Repeated::Features(ids) => {
                for id in ids {
                    let output = self.model.output(id).filter(|o| !o.tools.is_empty());
                    for tool in &output.ok_or_else(|| self.nothing_to_repeat(id))?.tools {
                        if tool.is_again() || tool.copy.is_some() {
                            return Err(unknown("of a feature that repeats others or works on edges or faces"));
                        }
                        // With lines of its own, as nothing else is made of this one.
                        let bounds = Brep::of(&Arc::new(tool.shape.build(&mut Registry::default())?)).bounds;
                        if self.goes_through(id)
                            && let Recipe::Prism { plane: along, .. } | Recipe::Turned { axis: along, .. } = &tool.shape
                        {
                            let far = along.z * bounds.min.dist(bounds.max);
                            loose.extend([far, -far]);
                        }
                        boxes.push(bounds);
                    }
                }
            }
            // Which point of a part counts is not known. It can be the origin.
            Repeated::Occurrences(ids) => {
                for id in ids {
                    boxes.push(self.reach_of_part(id)?);
                }
                loose.push(-Bounds::of(boxes.iter().flat_map(|b| [b.min, b.max])).centre());
            }
        }
        let middle = Bounds::of(boxes.iter().flat_map(|b| [b.min, b.max])).centre();
        Ok(std::iter::once(V3::ZERO).chain(loose).map(|by| middle + by).collect())
    }

    fn goes_through(&self, id: &str) -> bool {
        self.model.doc.feature(id).is_some_and(|f| match &f.what {
            What::Extrude(e) => matches!(e.extent, Extent::All { .. }),
            What::Hole(hole) => hole.depth.is_none(),
            _ => false,
        })
    }

    fn reach_of_part(&self, id: &str) -> Result<Bounds> {
        let place = *self.step.places.get(id).ok_or_else(|| self.nothing_to_repeat(id))?;
        let doc = &self.model.doc;
        let component = &doc.occurrence(id).ok_or_else(|| self.nothing_to_repeat(id))?.places;
        let holds = |f: &Feature| f.component == *component && matches!(f.what, What::Occurrence(_));
        let bodies: Vec<_> = self.step.bodies.iter().filter(|b| b.component == *component).collect();
        if doc.timeline.iter().any(holds) || bodies.is_empty() {
            return Err(unknown("of a part with parts in it, or with nothing"));
        }
        let boxes = bodies.iter().map(|b| Brep::of(&Arc::new(b.solid.moved(&place))).bounds);
        Ok(Bounds::of(boxes.flat_map(|b| [b.min, b.max])))
    }
}

struct Start {
    /// How far along the path the copies begin.
    along: f64,
    /// The point of the path about which they turn, and the normal of the plane it is in.
    turning: Option<(Spot, V3)>,
}

impl Start {
    fn same(&self, other: &Start) -> bool {
        let at = |start: &Start| start.turning.map_or(V3::ZERO, |(spot, _)| spot.at);
        (self.along - other.along).abs() < NEAR && at(self).dist(at(other)) < NEAR
    }
}

fn start(path: &Path, middle: V3, turns: bool) -> Result<Start> {
    let near = path.nearest(middle);
    if (path.closed || turns) && near.iter().any(|(_, spot)| spot.at.dist(near[0].1.at) >= NEAR) {
        return Err(unknown("of something that two parts of it are as near to"));
    }
    // A closed path begins where it is nearest.
    let along = if path.closed { near[0].0 } else { 0.0 };
    let mut turning = None;
    if turns {
        if path.is_around(middle) {
            return Err(unknown("that turns round the middle of what is repeated"));
        }
        let normal = path.normal().ok_or_else(|| unknown("that turns and is not in one plane"))?;
        // At a corner it goes as the piece that comes first on the way.
        turning = near.first().map(|(_, spot)| (*spot, normal));
    }
    Ok(Start { along, turning })
}
