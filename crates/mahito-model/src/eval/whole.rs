//! Moves, copies, removes, splits and scales whole bodies.

use mahito_kernel::{divide, prism};

use super::*;

/// What is on one side of a cut has to be more than this part of a body.
const SOME: f64 = 1e-12;

/// What splits a body: all that is behind it, as a solid that reaches past every body it is for.
enum Blade {
    /// Behind a plane, which looks along z.
    Flat(Frame),
    /// Within a cylinder about z.
    Round(Frame, f64),
}

impl Blade {
    /// The name is for the face it leaves on a body.
    fn solid(&self, registry: &mut Registry, bounds: &Bounds, name: mahito_kernel::Label) -> Result<Solid> {
        let (Blade::Flat(frame) | Blade::Round(frame, _)) = self;
        let (middle, size) = (frame.local(bounds.centre()), bounds.size().max(1.0));
        let other: mahito_kernel::Label = format!("{name}:end").into();
        let ends = |end| Ends { start: other.clone(), end, ranks: [0; 2], ways: Ways::RANKS, up: V3::ZERO };
        Ok(match self {
            Blade::Flat(_) => {
                let c = v2(middle.x, middle.y);
                let corners = [v2(-size, -size), v2(size, -size), v2(size, size), v2(-size, size)].map(|d| c + d);
                let side = |i: usize| (Curve::Line { a: corners[i], b: corners[(i + 1) % 4] }, other.clone());
                let profile = Profile::new(vec![(0..4).map(side).collect()]);
                prism(registry, frame, &profile, middle.z.min(0.0) - size, 0.0, 0.0, &ends(name))?
            }
            Blade::Round(_, r) => {
                let profile = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), *r), name.clone())]]);
                prism(registry, frame, &profile, middle.z - size, middle.z + size, 0.0, &ends(other.clone()))?
            }
        })
    }
}

fn all_round(bodies: &[Arc<Body>]) -> Bounds {
    bodies.iter().fold(Bounds::EMPTY, |all, b| all.join(&b.solid.bounds()))
}

impl Work<'_> {
    pub(super) fn whole(&mut self, w: &mut Whole) -> Result<()> {
        match w {
            Whole::Move { bodies, by } => {
                let bodies = self.listed(bodies)?;
                let by = self.motion(by)?;
                self.move_threads(&bodies, &by);
                for body in bodies {
                    self.reshape(&body.id, body.solid.moved(&by));
                }
            }
            Whole::Copy { bodies } => {
                let mut list = self.listed(bodies)?;
                // They come in the order they were given in.
                list.sort_by_key(|b| bodies.iter().position(|id| *id == b.id));
                for (k, body) in list.into_iter().enumerate() {
                    let mark = format!("#{}.{k}", self.feature);
                    let mut copy = Solid::clone(&body.solid);
                    for face in &mut copy.faces {
                        face.label = format!("{}{mark}", face.label).into();
                    }
                    let threads = self.threads_on(&body).map(|w| w.copied(&Frame::WORLD, &mark)).collect::<Vec<_>>();
                    self.step.output.threads.extend(threads);
                    let id = self.new_body(Lump::new(Arc::new(copy)), Some(&body.id));
                    self.call_after(&id, &body.id);
                }
            }
            Whole::Remove { body } => {
                let id = self.body(body)?.id.clone();
                self.step.bodies.retain(|b| b.id != id);
            }
            Whole::Split { bodies, by } => self.split(bodies, by)?,
            Whole::Divide { faces, by } => {
                let mut jobs: Vec<(Arc<Body>, Vec<usize>)> = Vec::new();
                for (body, f) in self.faces(faces)? {
                    match jobs.iter_mut().find(|(b, _)| b.id == body.id) {
                        Some((_, list)) => list.push(f),
                        None => jobs.push((body, vec![f])),
                    }
                }
                let bodies: Vec<_> = jobs.iter().map(|(body, _)| body.clone()).collect();
                bodies.iter().try_for_each(|body| self.is_no_sheet(body))?;
                let (blade, name) = (self.blade(by)?, self.label("cut"));
                let tool = blade.solid(&mut self.model.registry, &all_round(&bodies), name.clone())?;
                let Some(along) = tool.faces.iter().find(|f| f.label == name).map(|f| f.surface.clone()) else {
                    return Err(ModelError::model("What is to divide those faces goes through none of them."));
                };
                let mut hit = false;
                for (body, faces) in jobs {
                    if let Some(divided) = divide(body.brep(), &faces, &tool, &along, |e| self.begins(body.brep(), e))?
                    {
                        hit = true;
                        self.reshape(&body.id, divided);
                    }
                }
                if !hit {
                    return Err(ModelError::model("What is to divide those faces goes through none of them."));
                }
            }
            Whole::Scale { bodies, about, factor } => {
                let bodies = self.listed(bodies)?;
                let (about, k) = (self.point(about)?, self.value(factor));
                if k <= 0.0 {
                    return Err(ModelError::model("The factor of a scale has to be above zero."));
                }
                for body in bodies {
                    if self.threads_on(&body).next().is_some() {
                        return Err(ModelError::needs_fusion("Scaling a body with a thread"));
                    }
                    self.reshape(&body.id, body.solid.scaled(about, k)?);
                }
            }
        }
        Ok(())
    }

    /// The bodies it is for, in the order of their component.
    fn listed(&self, ids: &[String]) -> Result<Vec<Arc<Body>>> {
        ids.iter().try_for_each(|id| self.body(id).map(|_| ()))?;
        let bodies: Vec<_> = self.own().filter(|b| ids.contains(&b.id)).cloned().collect();
        if bodies.is_empty() {
            return Err(ModelError::model("It has no bodies of its component to work on."));
        }
        bodies.iter().try_for_each(|body| self.is_no_sheet(body))?;
        Ok(bodies)
    }

    /// What becomes of the bends of a sheet nobody has measured.
    fn is_no_sheet(&self, body: &Body) -> Result<()> {
        if body.solid.faces.iter().any(|f| self.model.doc.is_of_sheet(&f.label)) {
            return Err(ModelError::needs_fusion("Moving, copying, splitting or scaling a body of sheet metal"));
        }
        Ok(())
    }

    /// Where a circle begins in Fusion, if it comes from one in a sketch that was extruded, at -x of that, or from a hole
    /// without a head, at x of a sketch on what that goes into.
    fn begins(&self, brep: &Brep, e: usize) -> Option<V3> {
        let edge = &brep.edges[e];
        let EdgeCurve::Circle { frame, r, .. } = &edge.curve else { return None };
        let [one, two] = edge.faces.map(|f| &brep.solid.faces[brep.faces[f as usize].source as usize]);
        let side = if one.surface.is_plane() { two } else { one };
        let flat = one.surface.is_plane() || two.surface.is_plane();
        let round = matches!(side.surface, Surface::Cylinder { .. }) && side.up != V3::ZERO;
        let (maker, _) = side.label.split_once(':').filter(|_| flat && round)?;
        let way = match &self.model.doc.feature(maker)?.what {
            What::Extrude(_) => -side.up,
            What::Hole(Hole { head: None, turned: false, .. }) => side.up,
            _ => return None,
        };
        Some(frame.o + way.unit() * *r)
    }

    /// Puts another solid in the place of a body, which stays the one it was.
    fn reshape(&mut self, id: &str, solid: Solid) {
        self.replace(id, vec![Lump::new(Arc::new(solid))]);
    }

    fn motion(&self, by: &mut Moving) -> Result<Frame> {
        let to = |x: &Quantity, y: &Quantity, z: &Quantity| v3(self.value(x), self.value(y), self.value(z));
        Ok(match by {
            Moving::Free(matrix) => Frame::from_matrix(matrix),
            Moving::Steps { x, y, z } => Frame::translation(to(x, y, z)),
            Moving::Along { line, distance } => Frame::translation(self.heading(line)?.1 * self.value(distance)),
            Moving::Turn { axis, angle } => {
                let (o, d) = self.heading(axis)?;
                Frame::rotation(o, d, self.value(angle))
            }
            Moving::Onto { from, to } => Frame::translation(self.point(to)? - self.point(from)?),
            Moving::Place { point, x, y, z } => Frame::translation(to(x, y, z) - self.point(point)?),
        })
    }

    fn threads_on(&self, body: &Body) -> impl Iterator<Item = &ThreadPlace> {
        let on = |w: &&ThreadPlace| w.component == self.component && w.round(body).iter().any(|(name, ..)| w.has(name));
        self.step.threads.iter().filter(on)
    }

    /// Takes the threads along with bodies that move. One can be on others as well, and stays there.
    fn move_threads(&mut self, bodies: &[Arc<Body>], by: &Frame) {
        let moves = |b: &&Arc<Body>| bodies.iter().any(|m| m.id == b.id);
        let rest: Vec<_> = self.step.bodies.iter().filter(|b| !moves(b)).cloned().collect();
        let all = std::mem::take(&mut self.step.threads);
        for w in &all {
            if w.component != self.component {
                self.step.threads.push(w.clone());
                continue;
            }
            self.step.threads.extend(w.clone().left(&all, &rest));
            self.step.threads.extend(w.clone().left(&all, bodies).iter().map(|w| w.copied(by, "")));
        }
    }

    /// Calls a body that is new to the document after the one it is a copy or a part of, as Fusion does. One that has
    /// a name of Fusion's leaves it the next of those.
    fn call_after(&mut self, id: &str, source: &str) {
        let doc = &self.model.doc;
        let Some(name) = doc.bodies.get(source).filter(|_| self.fresh.contains(id)) else { return };
        if name.strip_prefix("Body").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            return;
        }
        let taken = |name: &String| self.own().any(|b| b.id != id && doc.bodies.get(&b.id) == Some(name));
        let mut name = format!("{name} (1)");
        while taken(&name) {
            name += " (1)";
        }
        self.model.doc.bodies.insert(id.to_owned(), name);
    }

    fn blade(&self, by: &mut Cutter) -> Result<Blade> {
        match by {
            Cutter::Plane(plane) => Ok(Blade::Flat(self.seat(plane)?)),
            Cutter::Curve([sketch, id]) => {
                let frame = self.feature_frame(sketch)?;
                let lost =
                    || ModelError::new("LOST_REFERENCE", format!("The curve '{id}' is not in its sketch any more."));
                match self.drawn_curve(sketch, id)?.ok_or_else(lost)?.plain() {
                    Some(Curve::Line { a, b }) => {
                        let d = (frame.at(b) - frame.at(a)).unit();
                        Ok(Blade::Flat(Frame::new(frame.at(a), d.cross(frame.z), d)))
                    }
                    Some(Curve::Arc { c, r, .. }) if self.is_circle(sketch, id) => {
                        Ok(Blade::Round(Frame { o: frame.at(c), ..frame }, r))
                    }
                    _ => Err(ModelError::needs_fusion("Splitting along a curve other than a line or a circle")),
                }
            }
            Cutter::Round(face) => {
                let (body, f) = self.face(face)?;
                let brep = body.brep();
                let whole = brep.faces[f].loops.iter().flatten().any(|(e, _)| brep.edges[*e as usize].closed());
                let out = !brep.solid.faces[brep.faces[f].source as usize].flip;
                match *brep.surface(f) {
                    Surface::Cylinder { o, axis, r } if whole && out => {
                        Ok(Blade::Round(Frame::from_normal(o, axis), r))
                    }
                    _ => Err(ModelError::needs_fusion(
                        "Splitting by a face other than a flat one or the whole outside of a cylinder",
                    )),
                }
            }
        }
    }

    fn is_circle(&self, sketch: &str, id: &str) -> bool {
        let drawn = self.model.doc.sketch(sketch).and_then(|s| s.geometry(s.curve(id)?).plain());
        drawn.is_some_and(|curve| curve.is_circle())
    }

    fn split(&mut self, bodies: &[String], by: &mut Cutter) -> Result<()> {
        let blade = self.blade(by)?;
        let bodies = self.listed(bodies)?;
        let bounds = all_round(&bodies);
        let [behind, front] = ["behind", "front"].map(|name| self.label(name));
        let behind = Arc::new(blade.solid(&mut self.model.registry, &bounds, behind)?);
        let front = Arc::new(blade.solid(&mut self.model.registry, &bounds, front)?);
        let mut cut = Vec::new();
        for body in bodies {
            let kept = self.made(Job::Combined(body.solid.clone(), behind.clone(), Op::Intersection))?;
            let off = self.made(Job::Combined(body.solid.clone(), front.clone(), Op::Difference))?;
            let least = SOME * body.solid.facet_volume();
            if kept.solid.facet_volume() <= least || off.solid.facet_volume() <= least {
                continue;
            }
            let ([kept], [off]) = (kept.lumps(), off.lumps()) else {
                // Which of them Fusion calls what goes by how the body was drawn.
                return Err(ModelError::needs_fusion("A split that leaves several pieces on one side"));
            };
            cut.push((body.id.clone(), kept.clone(), off.clone()));
        }
        if cut.is_empty() {
            return Err(ModelError::model("What is to split those bodies goes through none of them."));
        }
        for (id, kept, _) in &cut {
            if let Some(i) = self.step.bodies.iter().position(|b| b.id == *id) {
                self.step.bodies[i] = Arc::new(Body::new(id.clone(), &self.component, kept.clone()));
                self.step.output.bodies.push(id.clone());
            }
        }
        for (id, kept, off) in cut {
            let key = Document::split_key(&self.feature, &id, 0);
            let known = self.model.doc.splits.get(&key);
            let piece = known.and_then(|all| all.iter().find(|p| p.body != id)).map(|p| p.body.clone());
            let sides = [&kept, &off].map(|lump| (place_of(&lump.solid), names_in(&lump.solid)));
            let new = piece.is_none();
            let piece = match piece {
                Some(piece) => {
                    self.add_body(piece.clone(), off, Some(&id));
                    piece
                }
                None => self.new_body(off, Some(&id)),
            };
            self.call_after(&piece, &id);
            self.step.split_off.insert(piece.clone());
            if new {
                self.list_too(&id, &piece);
                let places = sides.each_ref().map(|(place, _)| *place);
                let pieces = [id, piece].into_iter().zip(sides).map(|(body, (place, faces))| Piece {
                    body,
                    faces,
                    among: among(&places, place),
                    from: None,
                });
                self.model.doc.splits.insert(key.clone(), pieces.collect());
            }
            self.splits.push(key);
        }
        Ok(())
    }

    /// Whether a body, or one that it was made from, may have been moved or scaled since a feature made it, so that it
    /// is not where its sketch is.
    pub(super) fn was_moved_since(&self, maker: &str, brep: &Brep) -> bool {
        let other = |id: &String| self.own().any(|b| b.id == *id && !std::ptr::eq(&**b.brep(), brep));
        self.done_since(
            maker,
            |w| matches!(w, Whole::Move { bodies, .. } | Whole::Scale { bodies, .. } if !bodies.iter().all(other)),
        )
    }

    /// An error if it is not known what Fusion repeats of these features, as their bodies can be others by now. What made
    /// a body is repeated as if that had never been moved, split or scaled, with what else was done to it before.
    pub(super) fn stays_as_made(&self, ids: &[&String]) -> Result<()> {
        let doc = &self.model.doc;
        let shifts = |w: &Whole| matches!(w, Whole::Move { .. } | Whole::Split { .. } | Whole::Scale { .. });
        let own = |body: &String| ids.iter().any(|id| made_by(id, body));
        let makes = |id: &&String| self.model.output(id).is_none_or(|o| o.bodies.iter().all(own));
        let first = ids.iter().filter_map(|id| doc.position(id)).min().unwrap_or(0);
        let last = ids.iter().filter_map(|id| doc.position(id)).max().unwrap_or(0);
        let here = doc.position(&self.feature).unwrap_or(doc.timeline.len());
        if !self.done_between(first..here, shifts) || !self.done_between(first..last, shifts) && ids.iter().all(makes) {
            return Ok(());
        }
        Err(ModelError::new(
            "NEEDS_FUSION",
            "What Fusion repeats of a feature whose body can have been moved, split or scaled since is only known \
             together with the one that made the body, and with nothing of that between them. Repeat it before that, or \
             repeat the body.",
        ))
    }

    /// Whether something like this was done to whole bodies of the component since a feature.
    fn done_since(&self, maker: &str, is: impl Fn(&Whole) -> bool) -> bool {
        let doc = &self.model.doc;
        let from = doc.position(maker).unwrap_or(0);
        self.done_between(from..doc.position(&self.feature).unwrap_or(doc.timeline.len()), is)
    }

    fn done_between(&self, among: std::ops::Range<usize>, is: impl Fn(&Whole) -> bool) -> bool {
        let done = |f: &Feature| matches!(&f.what, What::Whole(w) if is(w));
        let list = self.model.doc.timeline.get(among).unwrap_or_default();
        list.iter().any(|f| f.component == self.component && !f.suppressed && done(f))
    }
}
