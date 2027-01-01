//! Which way the rows of a rectangular pattern go, and where that puts its copies.

use mahito_kernel::{Shape, nearest};

use super::*;
use crate::doc::Way;

/// How near to the middle of a line another may cross it for both ends to be equally far.
const HALFWAY: f64 = 1e-6;

const TOUCHES: &str = "Joining a body to an image that it only touches in a point or along an edge";

/// Which way a row of a pattern goes.
#[derive(Clone, Debug)]
pub struct Course {
    /// Here, unless nobody knows.
    pub goes: Option<V3>,
    /// In Fusion, by the rules that are known of it.
    pub there: Option<V3>,
    /// Whether it goes there as its edge runs.
    pub runs: bool,
    /// Whether it could go another way there than it is drawn.
    pub turns: bool,
}

impl Model {
    /// Marks the circles whose angle has just become one that none can have, and those that have a good one again.
    /// Returns the place of the first of them.
    pub(super) fn circles_too_far(&mut self, before: &Model) -> Option<usize> {
        let mut first = None;
        for (i, feature) in self.doc.timeline.iter_mut().enumerate() {
            let What::Circular(Circular { angle, impossible, .. }) = &mut feature.what else { continue };
            let Some((now, _)) = self.values.get(&angle.name).copied() else { continue };
            let was = before.doc.feature(&feature.id).and_then(|f| match &f.what {
                What::Circular(p) => before.values.get(&p.angle.name).map(|(turn, _)| *turn),
                _ => None,
            });
            let good = now != 0.0 && now.abs() <= std::f64::consts::TAU + 1e-9;
            let is = !good && (*impossible || was != Some(now));
            if is != *impossible {
                *impossible = is;
                first = first.or(Some(i));
            }
        }
        first
    }

    /// What it is about an edge that has it run this way.
    pub(crate) fn way_along(&self, component: &str, edge: &EdgeRef, way: [f64; 3]) -> Result<Way> {
        let (body, e) = self.clone().work(component).edge(&mut edge.clone())?;
        let (brep, names) = (body.brep(), edge_names(body.brep(), e));
        Ok(Way::Read(if brep.edges[e].heads().dot(way.into()) < 0.0 { reversed(&names) } else { names }))
    }
}

impl Work<'_> {
    pub(super) fn mirror(&mut self, m: &mut Mirror) -> Result<()> {
        let plane = self.plane(&mut m.plane)?;
        let across = Frame::mirror(plane.o, plane.z);
        self.unturned = !m.forward;
        let unknown = |what: &str| Err(ModelError::needs_fusion(&format!("Joining {what} with `isCombine`")));
        let ids = match &m.what {
            Repeated::Bodies(ids) if m.combine => ids.clone(),
            Repeated::Features(_) if m.combine => return unknown("features to their images"),
            what => {
                // While a body is not there nobody can tell which of its edges that turns.
                self.unsure = m.forward && matches!(what, Repeated::Bodies(_));
                let made = self.repeat(what, vec![([1, 0], across)]);
                self.unsure &= made.is_err() || !matches!(what, Repeated::Bodies(_));
                return made;
            }
        };
        // Each body becomes one with its own image.
        let (mut wholes, mut apart, mark) = (Vec::new(), 0, format!("#{}.1", self.feature));
        for id in &ids {
            let body = self.body(id)?.solid.clone();
            let mut image = body.moved(&across);
            for face in &mut image.faces {
                face.label = format!("{}{mark}", face.label).into();
            }
            let image = Arc::new(image);
            let whole = self.made(Job::Combined(body.clone(), image.clone(), Op::Union)).map_err(|e| {
                // Fusion makes one body of what only touches, which would have no thickness there.
                if e.code == "MODEL_ERROR" { ModelError::needs_fusion(TOUCHES) } else { e }
            })?;
            let whole = whole.solid.clone();
            if lumps(&whole).len() > 1 {
                let shape = |solid: &Arc<Solid>| Shape::new(self.boundary(solid), mahito_kernel::Extent::Whole);
                if nearest(&shape(&body), &shape(&image), 1e-6).is_some() {
                    return Err(ModelError::needs_fusion(TOUCHES));
                }
                apart += 1;
            }
            wholes.push(whole);
        }
        if apart > 0 {
            if apart < ids.len() {
                return unknown("only some of the bodies to their images");
            }
            self.repeat(&m.what, vec![([1, 0], across)])?;
            let message = "What it mirrors does not become one with its image, so both are bodies of their own.";
            self.step.issue = Some(ModelError { warning: true, ..ModelError::model(message) });
            return Ok(());
        }
        if let Some((first, others)) = wholes.split_first() {
            let mut all = first.clone();
            for other in others {
                all = self.made(Job::Combined(all, other.clone(), Op::Union))?.solid.clone();
            }
            if lumps(&all).len() < ids.len() {
                return unknown("bodies that touch the images of others");
            }
        }
        for (id, whole) in ids.iter().zip(&wholes) {
            let known = self.step.output.threads.len();
            self.copy_threads(id, &across, &mark)?;
            // Where a face goes on in its image the two are one, with the name of the first.
            let is_there = |name: &str| whole.faces.iter().any(|face| *face.label == *name);
            for name in self.step.output.threads[known..].iter_mut().flat_map(|thread| &mut thread.faces) {
                if !is_there(name) {
                    name.truncate(name.len() - mark.len());
                }
            }
            self.replace(id, lumps(whole));
        }
        Ok(())
    }

    pub(super) fn rectangular(&mut self, p: &mut Rectangular) -> Result<()> {
        for row in p.rows_mut().filter(|row| matches!(row.axis, AxisRef::Face(_))) {
            if self.lofted(&mut row.axis)?.is_some() {
                return Err(sideways());
            }
        }
        let courses = self.courses(p)?;
        self.step.output.courses.clone_from(&courses);
        // Of none in either direction there is the original all the same, and nothing else.
        let none = p.rows().any(|row| self.value(&row.count).round() == 0.0);
        let (mut rows, whole_length) = (Vec::new(), p.whole);
        for (row, course) in p.rows_mut().zip(courses) {
            let why = if course.runs && matches!(row.way, Way::Read(_)) {
                "it no longer lies between the two faces that it did when that was read"
            } else if course.runs {
                "that is only measured for some edges of extruded lines"
            } else {
                "the other direction crosses it just halfway"
            };
            let d = course.goes.ok_or_else(|| unsure(why))?;
            let read = matches!((&row.way, &row.axis), (Way::Read(_), AxisRef::Edge(_)));
            if !read {
                // Axes and single lines go as they are drawn in an older document too.
                row.way = if row.way != Way::Drawn && course.turns { Way::Fusion } else { Way::Drawn };
            }
            let n = whole(self.value(&row.count), 0)?;
            let n = if none { 1 } else { n };
            // The whole length is that to one side.
            let (before, gaps) = (row.before(n), if row.symmetric { n / 2 } else { n - 1 });
            let distance = self.value(&row.distance);
            rows.push((d, if whole_length && gaps > 0 { distance / f64::from(gaps) } else { distance }, n, before));
        }
        let (d2, s2, n2, before2) = rows.get(1).copied().unwrap_or((V3::ZERO, 0.0, 1, 0));
        let (d1, s1, n1, before1) = rows[0];
        let mut moves = Vec::new();
        for (j, i) in (0..n2).flat_map(|j| (0..n1).map(move |i| (j, i))).filter(|at| *at != (before2, before1)) {
            let [k, l] = [i64::from(i) - i64::from(before1), i64::from(j) - i64::from(before2)];
            if p.without.contains(&[k, l]) {
                self.left_out.insert(moves.len());
            }
            moves.push(([k, l], Frame::translation(d1 * (s1 * k as f64) + d2 * (s2 * l as f64))));
        }
        self.repeat(&p.what, moves)
    }

    /// Spares ids for the bodies of the copies that are left out and that would have been made by now.
    pub(super) fn spare_ids(&mut self, at: usize) {
        while let Some((_, count, nth)) = self.spares.first().copied().filter(|(before, ..)| *before <= at) {
            self.spares.remove(0);
            for _ in 0..count {
                self.spare_id(nth);
            }
        }
    }

    /// Spares the id of the next body, for a copy that is left out. If that comes back it is a new body, as in Fusion.
    pub(super) fn spare_id(&mut self, nth: usize) {
        let (id, [i, j], doc) = (self.free_id(), self.places[nth], &mut self.model.doc);
        // As the pattern grows an id can go to another copy, whose name stays.
        if doc.copies.get(&id).is_some_and(|copy| copy.ends_with(&format!(" {}@{i},{j}", self.feature))) {
            doc.bodies.remove(&id);
            doc.copies.remove(&id);
            doc.made_of.remove(&id);
        }
        self.spare.insert(id);
    }

    /// The way each row goes, for as far as it is there to look at.
    pub(super) fn courses(&self, p: &mut Rectangular) -> Result<Vec<Course>> {
        let lines = p.rows_mut().map(|row| self.axis(&mut row.axis)).collect::<Result<Vec<_>>>()?;
        let middles = p.rows().map(|row| self.middle(&row.axis)).collect::<Result<Vec<_>>>()?;
        let course = |(i, row): (usize, &Row)| {
            let d = lines[i].1;
            let other = lines.get(1 - i).filter(|(_, other)| d.cross(*other).len() > 1e-9);
            let edge = if let AxisRef::Edge(edge) = &row.axis { Some(self.edge(&mut edge.clone())?) } else { None };
            let is_edge = edge.is_some();
            let runs = is_edge && middles[i].is_some() && other.is_none();
            let there = match (middles[i], other) {
                (Some(middle), Some((on, other))) => {
                    // From where it comes nearest to the other one towards its farther end.
                    let across = other.cross(d.cross(*other));
                    let beyond = (middle - *on).dot(across) / d.dot(across);
                    let unknown = is_edge && beyond.abs() < HALFWAY;
                    (!unknown).then_some(if beyond < -HALFWAY { -d } else { d })
                }
                _ if runs => {
                    let known = edge.as_ref().filter(|(body, _)| !self.model.was_unfolded(&body.solid));
                    known.and_then(|(body, e)| self.first_way(body, *e))
                }
                _ => Some(d),
            };
            let goes = match (&row.way, &edge) {
                (Way::Drawn, _) => Some(d),
                (Way::Read(sides), Some((body, e))) if runs => along(sides, &edge_names(body.brep(), *e), d),
                _ => there,
            };
            let turns = middles[i].is_some() && (is_edge || lines.len() > 1);
            Ok(Course { goes, there, runs, turns })
        };
        p.rows().enumerate().map(course).collect()
    }

    /// The middle of a line of a sketch or a straight edge. Axes go on for ever.
    fn middle(&self, axis: &AxisRef) -> Result<Option<V3>> {
        Ok(match axis {
            AxisRef::Line([sketch, line]) => {
                let (frame, s) = (self.feature_frame(sketch)?, self.model.doc.sketch(sketch));
                let drawn = s.and_then(|s| s.geometry(s.curve(line)?).plain());
                drawn.and_then(|c| if let Curve::Line { a, b } = c { Some(frame.at((a + b) * 0.5)) } else { None })
            }
            AxisRef::Edge(edge) => {
                let (body, e) = self.edge(&mut edge.clone())?;
                let edge = &body.brep().edges[e];
                matches!(edge.curve, EdgeCurve::Line).then(|| edge.middle())
            }
            AxisRef::Origin(_) | AxisRef::Face(_) | AxisRef::Feature(_) => None,
        })
    }

    /// The way an edge runs on the first of its faces in Fusion. It is known for one that is still as an
    /// extrusion made it, forwards or backwards from a profile of lines without holes.
    fn first_way(&self, body: &Body, e: usize) -> Option<V3> {
        let (brep, names) = (body.brep(), edge_names(body.brep(), e));
        let id = made_in(&names[0]);
        let feature = self.model.doc.feature(id).filter(|_| made_in(&names[1]) == id)?;
        let What::Extrude(Extrude { extent: Extent::Distance { distance, taper }, profiles, .. }) = &feature.what
        else {
            return None;
        };
        if self.value(taper) != 0.0 {
            return None;
        }
        let up = self.value(distance) >= 0.0;
        let sketch = self.model.doc.sketch(&profiles.first()?.sketch)?;
        let ends = brep.edges[e].vertices.map(|v| brep.vertices[v as usize]);
        let is = |a: V3, b: V3| {
            (ends[0].dist(a) < 1e-6 && ends[1].dist(b) < 1e-6) || (ends[0].dist(b) < 1e-6 && ends[1].dist(a) < 1e-6)
        };
        let made = &self.model.output(id)?.tools;
        // Joined to another body the edges of a tool are other ones.
        for tool in made.iter().filter(|tool| tool.operation == Operation::New || !tool.own.is_empty()) {
            let Recipe::Prism { plane, profile, from, to, ends: caps, .. } = &tool.shape else { continue };
            let [outer] = &profile.loops[..] else { continue };
            let count = outer.len();
            let place = |p: V2, z: f64| plane.at(p) + plane.z * z;
            let (corner, next) = (|i: usize| outer[i % count].0.start(), |i: usize| (i + 1) % count);
            // At its two ends: round the outline, seen from where the sketch looks.
            for (cap, z, sign) in [(&caps.start, *from, 1.0), (&caps.end, *to, if up { -1.0 } else { 1.0 })] {
                let on = |i: &usize| {
                    let (a, b) = (place(corner(*i), z), place(corner(next(*i)), z));
                    names.iter().any(|n| **n == **cap) && is(a, b)
                };
                if let Some(i) = (0..count).find(on) {
                    let along = (place(corner(next(i)), z) - place(corner(i), z)).unit();
                    return Some(along * if up { sign } else { -sign });
                }
            }
            // Between two sides: away from the sketch, but for one of them.
            if let Some(i) = (0..count).find(|i| is(place(corner(*i), *from), place(corner(*i), *to))) {
                let begins = begins(sketch, outer, id, up)?;
                return Some(if i == begins { -plane.z } else { plane.z });
            }
        }
        None
    }
}

/// The corner of an outline whose edge goes back to the sketch. That is where the outline begins, or for
/// one that goes backwards, where the first of its lines ends. It begins with the line that was drawn last,
/// if all were drawn the same way round and that is a side by itself. Otherwise nobody knows.
fn begins(sketch: &Sketch, outline: &Loop, feature: &str, up: bool) -> Option<usize> {
    let count = outline.len();
    let mut lines = Vec::new();
    for (i, (curve, label)) in outline.iter().enumerate() {
        let pieces: Vec<&str> = label.strip_prefix(&*format!("{feature}:side:"))?.split('+').collect();
        for piece in &pieces {
            let id = piece.rsplit('.').next()?;
            let nth = sketch.curves.iter().position(|c| c.id == id)?;
            let (Some(Curve::Line { a, b }), Some(Curve::Line { a: p, b: q })) =
                (curve.plain(), sketch.geometry(&sketch.curves[nth]).plain())
            else {
                return None;
            };
            // The outline of one that goes backwards is seen from behind.
            let seen = |p: V2| if up { p } else { v2(p.x, -p.y) };
            let (p, q) = (seen(p), seen(q));
            // A line that the outline only has a part of goes past its ends.
            if [p, q].iter().any(|p| a.dist(*p) + p.dist(b) > a.dist(b) + 1e-6) {
                return None;
            }
            lines.push((nth, (q - p).dot(b - a) > 0.0, i, pieces.len()));
        }
    }
    let (_, forwards, last, pieces) = *lines.iter().max()?;
    if pieces > 1 || lines.iter().any(|line| line.1 != forwards) {
        return None;
    }
    // The outline runs clockwise for whoever looks at a sketch that is extruded backwards.
    let corner = if forwards { last } else { (last + 1) % count };
    Some(if up { corner } else { (corner + count - 1) % count })
}

/// The way along an edge that has these faces on its left and its right. It lies between those two itself, and has
/// the first on its left the way of `d`.
fn along(sides: &[String; 2], own: &[String; 2], d: V3) -> Option<V3> {
    match own {
        [left, right] if left == right => None,
        _ if alike_edges(own, sides) => Some(d),
        _ if alike_edges(&reversed(own), sides) => Some(-d),
        _ => None,
    }
}

fn unsure(why: &str) -> ModelError {
    ModelError::new(
        "NEEDS_FUSION",
        format!(
            "Mahito does not know which way Fusion goes along this edge, as {why}. Have the pattern go along an axis or \
             a line of a sketch."
        ),
    )
}

pub(super) fn unsure_about() -> ModelError {
    ModelError::new(
        "NEEDS_FUSION",
        "Mahito does not know which way Fusion turns about this face, as it is not just extruded, revolved, drilled or \
         lofted between two sections. Have the pattern go all the way round, or about an axis or a line of a sketch.",
    )
}
