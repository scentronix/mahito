//! Which way the rows of a rectangular pattern go, and where that puts its copies.

use super::*;
use crate::doc::Way;

/// How near to the middle of a line another may cross it for both ends to be equally far.
const HALFWAY: f64 = 1e-6;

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
    /// What it is about an edge that has it run this way.
    pub(crate) fn way_along(&self, component: &str, edge: &EdgeRef, way: [f64; 3]) -> Result<Way> {
        let (body, e) = self.clone().work(component).edge(&mut edge.clone())?;
        let (brep, names) = (body.brep(), edge_names(body.brep(), e));
        Ok(Way::Read(if brep.edges[e].heads().dot(way.into()) < 0.0 { reversed(&names) } else { names }))
    }
}

impl Work<'_> {
    pub(super) fn rectangular(&mut self, p: &mut Rectangular) -> Result<()> {
        for row in p.rows_mut().filter(|row| matches!(row.axis, AxisRef::Face(_))) {
            if self.lofted(&mut row.axis)?.is_some() {
                return Err(sideways());
            }
        }
        let courses = self.courses(p)?;
        self.step.output.courses.clone_from(&courses);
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
            let (n, distance) = (whole(self.value(&row.count))?, self.value(&row.distance));
            rows.push((d, n, if whole_length && n > 1 { distance / f64::from(n - 1) } else { distance }));
        }
        let (d2, n2, s2) = rows.get(1).copied().unwrap_or((V3::ZERO, 1, 0.0));
        let (d1, n1, s1) = rows[0];
        let moves = (0..n2)
            .flat_map(|j| (0..n1).map(move |i| (i, j)))
            .skip(1)
            .map(|(i, j)| {
                let by = d1 * (s1 * f64::from(i)) + d2 * (s2 * f64::from(j));
                ([i.into(), j.into()], Frame::translation(by))
            })
            .collect();
        self.repeat(&p.what, moves)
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
            let (corner, next) = (|i: usize| outer[i % count].0.at(0.0), |i: usize| (i + 1) % count);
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
            let (Curve::Line { a, b }, Some(Curve::Line { a: p, b: q })) =
                (curve, sketch.geometry(&sketch.curves[nth]).plain())
            else {
                return None;
            };
            // The outline of one that goes backwards is seen from behind.
            let seen = |p: V2| if up { p } else { v2(p.x, -p.y) };
            let (p, q) = (seen(p), seen(q));
            // A line that the outline only has a part of goes past its ends.
            if [p, q].iter().any(|p| a.dist(*p) + p.dist(*b) > a.dist(*b) + 1e-6) {
                return None;
            }
            lines.push((nth, (q - p).dot(*b - *a) > 0.0, i, pieces.len()));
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

/// The feature that made what has this id or label: the `f2` of `f2:0` and `f2:side:f1.c3`.
fn made_in(name: &str) -> &str {
    name.split(':').next().unwrap_or_default()
}
