//! Sketches: points and curves in a plane, held by constraints and dimensions.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::{PI, TAU};

use mahito_kernel::arrange;
use mahito_kernel::build::{Curve, profile_contains};
use mahito_kernel::curves::{ALIKE, Drawn, JOIN, Oval, Part, Stretch, alike, cuts, knots, meets, round, shared};
use mahito_kernel::{Fitted, KernelError, Label, Loop, NurbsCurve, Profile, Pull, V2, V3, v2, v3};
use serde::{Deserialize, Serialize};

use crate::doc::{EdgeRef, FaceRef, PlaneRef, ProfileRef, Quantity};
use crate::eval::ModelError;
use crate::place::Axes;
use crate::units::Kind;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    pub plane: PlaneRef,
    /// Where it lies, if it is on a face or on a construction plane that can tilt. Missing on an origin plane,
    /// those parallel to one and a plane across a curve, which alone say it, and in a document of an older
    /// Mahito, which had rules of its own for a face and the planes parallel to it. The sketch keeps to those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Axes>,
    /// The first point is the origin, which never moves.
    pub points: Vec<Point>,
    pub curves: Vec<Entity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<Constraint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<Dimension>,
    /// Whether it has the edges of the face it is on, as one that is made with them, until somebody deletes
    /// one. Where nothing says so, it is told by the curves it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<bool>,
    /// The middles of the edges that it should have a curve for and has none that is right. Worked out with
    /// the sketch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lacks: Vec<[f64; 3]>,
    /// Whether its plane looks the other way than when the outlines in it came.
    #[serde(default, skip_serializing_if = "is_false")]
    pub turned: bool,
    /// Whether an outline in it has a side of which curves have come apart or together since it came.
    #[serde(default, skip_serializing_if = "is_false")]
    pub regrouped: bool,
    #[serde(default)]
    pub next: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub id: String,
    pub at: [f64; 2],
    #[serde(default, skip_serializing_if = "is_false")]
    pub fixed: bool,
}

pub(crate) fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    #[serde(flatten)]
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "is_false")]
    pub construction: bool,
    /// Held as it is, radii and all, like what is imported. Its points are fixed as well.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fixed: bool,
    /// Whether this arc or circle runs to the right in Fusion, as one that comes from a file.
    #[serde(default, skip_serializing_if = "is_false")]
    pub turned: bool,
    /// The edge this curve is the projection of. It follows the edge and is not solved for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected: Option<EdgeRef>,
    /// The face that the edge came with. A line then runs round that, with the face on its left seen from
    /// outside, and otherwise as the edge did when it was projected. Missing in an older document, where it runs
    /// as the edge in any case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<FaceRef>,
    /// Whether it last ran with that face on its left, seen from the front of the sketch. For a spline that came by
    /// itself: whether its edge had the first of its two faces by name on the left then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<bool>,
    /// Whether it is drawn along the side of a groove instead of its edge: the face fell apart, the outline goes on
    /// round one piece, and the edge is on another.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stands_in: bool,
}

/// Curves name their points. An arc runs counter-clockwise from `start` to `end`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "lowercase")]
pub enum Shape {
    Line {
        start: String,
        end: String,
    },
    Circle {
        centre: String,
        radius: f64,
    },
    Arc {
        centre: String,
        start: String,
        end: String,
    },
    /// Its axes have lines of their own, the first from `ends[0]` to `ends[1]` and the other from
    /// `ends[2]` to `ends[3]`. `major` goes from the centre to `ends[1]`, and need not be the longest;
    /// `ends[2]` is on its left, or with `minor` below zero on its right. One that is held can be without such lines,
    /// and does not show the ends.
    Ellipse {
        centre: String,
        ends: [String; 4],
        major: [f64; 2],
        minor: f64,
    },
    /// Runs from `start` to `end` the way `major` goes to the other axis. That is on its left, or with
    /// `minor` below zero on its right.
    EllipseArc {
        centre: String,
        start: String,
        end: String,
        major: [f64; 2],
        minor: f64,
    },
    /// The curve Fusion lays through some points. What pulls at its ends is in the constraints.
    Spline {
        points: Vec<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
    },
    /// Drawn towards its points without going through any but the first and the last. One that is held can
    /// be without the lines between them, and does not show the others.
    ControlSpline {
        points: Vec<String>,
        degree: usize,
        /// Those of the edge it is the projection of. Without them, its pieces are as long as each other.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        knots: Vec<f64>,
    },
}

impl Shape {
    pub fn points(&self) -> Vec<&String> {
        match self {
            Shape::Line { start, end } => vec![start, end],
            Shape::Circle { centre, .. } => vec![centre],
            Shape::Arc { centre, start, end } | Shape::EllipseArc { centre, start, end, .. } => {
                vec![centre, start, end]
            }
            Shape::Ellipse { centre, ends, .. } => std::iter::once(centre).chain(ends).collect(),
            Shape::Spline { points, .. } | Shape::ControlSpline { points, .. } => points.iter().collect(),
        }
    }

    fn points_mut(&mut self) -> Vec<&mut String> {
        match self {
            Shape::Line { start, end } => vec![start, end],
            Shape::Circle { centre, .. } => vec![centre],
            Shape::Arc { centre, start, end } | Shape::EllipseArc { centre, start, end, .. } => {
                vec![centre, start, end]
            }
            Shape::Ellipse { centre, ends, .. } => std::iter::once(centre).chain(ends).collect(),
            Shape::Spline { points, .. } | Shape::ControlSpline { points, .. } => points.iter_mut().collect(),
        }
    }

    /// The points it runs between, if it does not go round.
    pub fn ends(&self) -> Option<[&String; 2]> {
        match self {
            Shape::Line { start, end } | Shape::Arc { start, end, .. } | Shape::EllipseArc { start, end, .. } => {
                Some([start, end])
            }
            Shape::Spline { points, closed: false } | Shape::ControlSpline { points, .. } => {
                Some([points.first()?, points.last()?])
            }
            _ => None,
        }
    }

    pub fn is_spline(&self) -> bool {
        matches!(self, Shape::Spline { .. } | Shape::ControlSpline { .. })
    }

    /// Whether it is more than the lines, circles and arcs that bodies are made of.
    pub fn is_free(&self) -> bool {
        self.is_spline() || matches!(self, Shape::Ellipse { .. } | Shape::EllipseArc { .. })
    }
}

impl Entity {
    /// Whether nothing in the sketch moves it.
    pub fn is_held(&self) -> bool {
        self.fixed || self.projected.is_some()
    }

    /// Whether it is a spline that shows no control points between its ends, as one that came from a file or
    /// from an edge.
    pub fn is_bare(&self) -> bool {
        self.is_held() && matches!(self.shape, Shape::ControlSpline { .. })
    }
}

/// `on` names points and curves by id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Constraint {
    pub id: String,
    pub rule: Rule,
    pub on: Vec<String>,
    /// How hard a tangent or a handle pulls at the end of a spline, which it keeps from when it was
    /// made. Below zero for a tangent, the spline runs out of its curve instead of into it. A handle
    /// pulls by this for every cm of half its length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rule {
    /// A point on another point, or on a curve.
    Coincident,
    Horizontal,
    Vertical,
    /// Two points at one height, or one above the other.
    LevelPoints,
    PlumbPoints,
    Parallel,
    Perpendicular,
    Collinear,
    Tangent,
    Equal,
    Concentric,
    /// A point halfway along a line.
    Midpoint,
    /// Two points or curves mirrored in a line, named last.
    Symmetry,
    /// The corners of a regular polygon, in order and counter-clockwise.
    Polygon,
    /// An end of a spline halfway along the line that is its tangent handle: the point, the line and the
    /// spline.
    Handle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    pub value: Quantity,
    pub measure: Measure,
    pub on: Vec<String>,
    /// Where its text sits.
    #[serde(default)]
    pub text: [f64; 2],
    /// Which of the ways to draw the same measure is meant: a point left or right of another, one of
    /// the angles two lines make. Settled the first time it is solved, by how the sketch is drawn
    /// then, so that a value may pass through zero, change its sign, and come back. (Points that lie
    /// on each other are in no direction, so an aligned distance of nothing forgets which it was.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Measure {
    /// Between two points, straight, along x or along y.
    Distance,
    DistanceX,
    DistanceY,
    /// Between a line and a point or a parallel line.
    Offset,
    Radius,
    Diameter,
    Angle,
    /// Of an ellipse.
    MajorRadius,
    MinorRadius,
}

impl Measure {
    pub fn kind(self) -> Kind {
        if self == Measure::Angle { Kind::Angle } else { Kind::Length }
    }
}

const ONLY: &str = "A spline is only tangent to a line or an arc, at an end they share.";

pub fn origin() -> Point {
    Point { id: "p0".into(), at: [0.0, 0.0], fixed: true }
}

impl Sketch {
    pub fn new(plane: PlaneRef) -> Sketch {
        Sketch {
            plane,
            frame: None,
            points: vec![origin()],
            curves: Vec::new(),
            constraints: Vec::new(),
            dimensions: Vec::new(),
            edges: None,
            lacks: Vec::new(),
            turned: false,
            regrouped: false,
            next: 1,
        }
    }

    pub fn fresh(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}{}", self.next);
        self.next += 1;
        id
    }

    pub fn add_point(&mut self, at: V2) -> String {
        let id = self.fresh("p");
        self.points.push(Point { id: id.clone(), at: [at.x, at.y], fixed: false });
        id
    }

    pub fn add_curve(&mut self, shape: Shape) -> String {
        let id = self.fresh("c");
        self.curves.push(Entity {
            id: id.clone(),
            shape,
            construction: false,
            fixed: false,
            turned: false,
            projected: None,
            face: None,
            ahead: None,
            stands_in: false,
        });
        id
    }

    pub fn point(&self, id: &str) -> Option<&Point> {
        self.points.iter().find(|p| p.id == id)
    }

    pub fn at(&self, id: &str) -> V2 {
        self.point(id).map_or(v2(0.0, 0.0), |p| v2(p.at[0], p.at[1]))
    }

    pub fn curve(&self, id: &str) -> Option<&Entity> {
        self.curves.iter().find(|c| c.id == id)
    }

    /// The points that only say how a curve runs, and that a sketch does not show: the ends of the axes of
    /// an ellipse, and the control points between the ends of a spline, where no lines come with them.
    pub fn unseen(&self) -> BTreeSet<&str> {
        fn within(c: &Entity) -> &[String] {
            match &c.shape {
                Shape::Ellipse { ends, .. } => ends,
                Shape::ControlSpline { points, .. } if points.len() > 2 => &points[1..points.len() - 1],
                _ => &[],
            }
        }
        let held = self.curves.iter().filter(|c| c.is_held());
        let mut out: BTreeSet<&str> = held.flat_map(within).map(String::as_str).collect();
        if !out.is_empty() {
            for end in self.curves.iter().filter_map(|c| c.shape.ends()).flatten() {
                out.remove(end.as_str());
            }
        }
        out
    }

    /// The exact curve an entity draws.
    pub fn geometry(&self, entity: &Entity) -> Drawn {
        let whole = |centre: &String, major: &[f64; 2], minor: f64| Oval {
            c: self.at(centre),
            major: v2(major[0], major[1]),
            minor,
            start: 0.0,
            sweep: TAU,
        };
        Drawn::Plain(match &entity.shape {
            Shape::Line { start, end } => Curve::Line { a: self.at(start), b: self.at(end) },
            Shape::Circle { centre, radius } => Curve::circle(self.at(centre), *radius),
            Shape::Arc { centre, start, end } => {
                let (c, a, b) = (self.at(centre), self.at(start), self.at(end));
                let from = (a - c).angle();
                let mut sweep = ((b - c).angle() - from).rem_euclid(TAU);
                if sweep < 1e-12 {
                    sweep = TAU;
                }
                Curve::Arc { c, r: a.dist(c), start: from, sweep }
            }
            Shape::Ellipse { centre, major, minor, .. } => return Drawn::Oval(whole(centre, major, *minor)),
            Shape::EllipseArc { centre, start, end, major, minor } => {
                let oval = whole(centre, major, *minor);
                let from = round(oval.angle(self.at(start)));
                let sweep = (oval.angle(self.at(end)) - from).rem_euclid(TAU);
                return Drawn::Oval(Oval { start: from, sweep, ..oval });
            }
            Shape::Spline { points, .. } | Shape::ControlSpline { points, .. } => match self.strand(entity) {
                Ok(curve) => return Drawn::Spline(curve),
                // Points in one place: `undrawn` says so.
                Err(_) => Curve::Line { a: self.at(&points[0]), b: self.at(&points[0]) },
            },
        })
    }

    /// The curve of a spline.
    fn strand(&self, entity: &Entity) -> Result<NurbsCurve, KernelError> {
        self.rope_of(entity).ok_or_else(|| KernelError::Impossible("The spline has lost a point.".into()))?.curve(
            &|i| {
                let at = self.points[i / 2].at;
                v2(at[0], at[1])
            },
        )
    }

    /// A fitted spline as it is drawn now, to see how its ends run.
    pub fn fitted(&self, id: &str) -> Option<Fitted> {
        let entity = self.curve(id)?;
        let Shape::Spline { points, closed } = &entity.shape else { return None };
        let at = |i: usize| v2(self.points[i / 2].at[0], self.points[i / 2].at[1]);
        let ends = self.rope_of(entity)?.pulls.map(|p| p.map(|p| p.now(&at)));
        Some(Fitted { points: points.iter().map(|p| self.at(p)).collect(), closed: *closed, ends })
    }

    /// Why a spline of the sketch cannot be drawn, if one cannot.
    pub fn undrawn(&self) -> Option<KernelError> {
        self.curves.iter().filter(|c| c.shape.is_spline()).find_map(|c| self.strand(c).err())
    }

    /// The number of a point's first coordinate.
    fn number(&self, id: &str) -> Option<usize> {
        self.points.iter().position(|p| p.id == id).map(|i| i * 2)
    }

    /// What a spline hangs on, as numbers of coordinates.
    fn rope_of(&self, entity: &Entity) -> Option<Rope> {
        let number = |id: &String| self.number(id);
        match &entity.shape {
            Shape::ControlSpline { points, degree, knots } => {
                let points = points.iter().map(number).collect::<Option<_>>()?;
                Some(Rope { points, closed: false, degree: Some(*degree), knots: knots.clone(), pulls: [None; 2] })
            }
            Shape::Spline { points: ids, closed } => {
                let mut pulls = [None; 2];
                for k in self.constraints.iter().filter(|k| k.on.contains(&entity.id)) {
                    let Some(strength) = k.strength else { continue };
                    if k.rule == Rule::Handle {
                        let Shape::Line { start, end } = &self.curve(&k.on[1])?.shape else { return None };
                        let by = Guide::Handle(number(start)?, number(end)?);
                        pulls[usize::from(k.on[0] != ids[0])] = Some(Tug { by, strength });
                        continue;
                    }
                    let other = &self.curve(k.on.iter().find(|c| **c != entity.id)?)?.shape;
                    let [start, end] = other.ends()?;
                    let last = start != ids.first()? && end != ids.first()?;
                    let shared = if last { ids.last()? } else { &ids[0] };
                    let by = match other {
                        Shape::Arc { centre, .. } => Guide::Arc(number(centre)?, number(shared)?, shared == start),
                        _ => Guide::Line(number(shared)?, number(if shared == start { end } else { start })?),
                    };
                    pulls[usize::from(last)] = Some(Tug { by, strength });
                }
                let points = ids.iter().map(number).collect::<Option<_>>()?;
                Some(Rope { points, closed: *closed, degree: None, knots: Vec::new(), pulls })
            }
            _ => None,
        }
    }

    /// The lines that belong to a curve and go with it: the axes of an ellipse, the frame of a control
    /// point spline and the handles of a fitted one.
    pub fn lines_of(&self, id: &str) -> Vec<String> {
        let Some(entity) = self.curve(id) else { return Vec::new() };
        let between = |p: &String, q: &String| {
            let is = |c: &&Entity| c.shape.ends().is_some_and(|ends| ends == [p, q] || ends == [q, p]);
            let lines = || self.curves.iter().filter(|c| matches!(c.shape, Shape::Line { .. })).filter(is);
            lines().find(|c| c.construction).or_else(|| lines().next()).map(|c| c.id.clone())
        };
        match &entity.shape {
            Shape::Ellipse { ends: [a, b, c, d], .. } => [between(a, b), between(c, d)].into_iter().flatten().collect(),
            Shape::ControlSpline { points, .. } => points.windows(2).filter_map(|w| between(&w[0], &w[1])).collect(),
            Shape::Spline { .. } => {
                let handles = self.constraints.iter().filter(|k| k.rule == Rule::Handle && k.on[2] == id);
                handles.map(|k| k.on[1].clone()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Moves a point, and with it what hangs on it: the axes of an ellipse on its centre, and a handle on
    /// the end of its spline. The end of a handle takes the other end round. A fixed point stays, and so
    /// does all of that.
    pub fn shift(&mut self, id: &str, by: V2) {
        if self.point(id).is_some_and(|p| p.fixed) {
            return;
        }
        let mut moved = vec![(id.to_owned(), by)];
        for c in &self.curves {
            if let Shape::Ellipse { centre, ends, .. } = &c.shape
                && centre == id
            {
                moved.extend(ends.iter().map(|p| (p.clone(), by)));
            }
        }
        for k in self.constraints.iter().filter(|k| k.rule == Rule::Handle) {
            let Some([start, end]) = self.curve(&k.on[1]).and_then(|c| c.shape.ends()) else { continue };
            if k.on[0] == id {
                moved.extend([start, end].map(|p| (p.clone(), by)));
            } else if start == id || end == id {
                moved.push((if start == id { end } else { start }.clone(), -by));
            }
        }
        for (id, by) in moved {
            if let Some(p) = self.points.iter_mut().find(|p| p.id == id && !p.fixed) {
                p.at = [p.at[0] + by.x, p.at[1] + by.y];
            }
        }
    }

    /// The line that is the tangent handle of a spline at one of its points.
    pub fn handle_at(&self, spline: &str, point: &str) -> Option<String> {
        let at = |k: &&Constraint| k.rule == Rule::Handle && k.on[2] == spline && k.on[0] == point;
        self.constraints.iter().find(at).map(|k| k.on[1].clone())
    }

    /// Whether a line is a tangent handle of a spline.
    pub fn is_handle(&self, id: &str) -> bool {
        self.constraints.iter().any(|k| k.rule == Rule::Handle && k.on[1] == id)
    }

    /// Whether anything pulls at the first and the last point of a spline, and whether that is a handle.
    pub fn pulls(&self, id: &str) -> [Option<bool>; 2] {
        let rope = self.curve(id).and_then(|c| self.rope_of(c));
        rope.map_or([None; 2], |r| r.pulls.map(|p| p.map(|p| matches!(p.by, Guide::Handle(..)))))
    }

    /// Lets a line or an arc that shares an end with a spline pull at it, as `addTangent` does: with the
    /// strength the curve has there by itself. Of two, both get the mean.
    pub fn pull(&mut self, id: String, on: Vec<String>, spline: &str) -> Result<(), String> {
        let (last, into) = self.shared(&on, spline).ok_or(ONLY)?;
        let pull = self.fitted(spline).ok_or(ONLY)?.pull(last).map_err(|e| e.to_string())?;
        let mut strength = pull.strength;
        for k in self.constraints.iter_mut().filter(|k| k.rule == Rule::Tangent && k.on.iter().any(|c| c == spline)) {
            if let Some(first) = &mut k.strength {
                strength = (first.abs() + strength) * 0.5;
                *first = strength.copysign(*first);
            }
        }
        let strength = Some(if pull.along.dot(into) < 0.0 { -strength } else { strength });
        self.constraints.push(Constraint { id, rule: Rule::Tangent, on, strength });
        Ok(())
    }

    /// Which end a spline shares with a line or an arc it is tangent to, and how that runs away from there.
    fn shared(&self, on: &[String], spline: &str) -> Option<(bool, V2)> {
        let other = self.curve(on.iter().find(|c| *c != spline)?)?;
        let own = self.curve(spline)?.shape.ends()?;
        let (Shape::Line { .. } | Shape::Arc { .. }) = &other.shape else { return None };
        let [start, end] = other.shape.ends()?;
        let last = own.iter().position(|p| *p == start || *p == end)? == 1;
        let (at, sign) = if own[usize::from(last)] == start { (0.0, 1.0) } else { (1.0, -1.0) };
        Some((last, self.geometry(other).run(at) * sign))
    }

    /// Reads how hard the tangents and the handles of a spline pull off the curve another program draws,
    /// for those that do not say it.
    pub fn read_pulls(&mut self, spline: &str, control: &[V2]) {
        let Some(Shape::Spline { points, .. }) = self.curve(spline).map(|c| &c.shape) else { return };
        let through = Fitted::new(points.iter().map(|p| self.at(p)).collect(), false);
        let Ok(plain) = through.curve() else { return };
        if plain.points.len() != control.len() {
            return;
        }
        let curve = NurbsCurve { points: control.iter().map(|p| v3(p.x, p.y, 0.0)).collect(), ..plain };
        let first = points[0].clone();
        for i in (0..self.constraints.len()).filter(|&i| self.constraints[i].strength.is_none()).collect::<Vec<_>>() {
            let k = &self.constraints[i];
            let (last, into, half) = match (k.rule, &k.on[..]) {
                (Rule::Tangent, on) if on.iter().any(|c| c == spline) => {
                    let Some((last, into)) = self.shared(on, spline) else { continue };
                    (last, into, 1.0)
                }
                (Rule::Handle, [point, line, of]) if of == spline => {
                    let Some([start, end]) = self.curve(line).and_then(|c| c.shape.ends()) else { continue };
                    let whole = self.at(end) - self.at(start);
                    (*point != first, whole, whole.len() * 0.5)
                }
                _ => continue,
            };
            let pull = through.pulled(last, &curve);
            self.constraints[i].strength = Some((pull.strength / half).copysign(pull.along.dot(into)));
        }
    }

    /// A point that a curve of an outline has for itself, for as long as it is apart from what it met: `c2e` where c2
    /// ends and nothing begins, as on a groove, and `p5c2` where it had p5, which others have elsewhere now.
    pub fn own_point(&mut self, id: &str) -> String {
        if self.points.iter().all(|p| p.id != id) {
            self.points.push(Point { id: id.to_owned(), at: [0.0; 2], fixed: false });
        }
        id.to_owned()
    }

    fn is_own_point(id: &str) -> bool {
        id.contains('c')
    }

    /// The point that a curve has when nothing is apart.
    pub fn first_name(id: &str) -> Option<&str> {
        id.split('c').next().filter(|first| !first.is_empty())
    }

    pub fn set_ends(&mut self, curve: &str, [from, to]: [String; 2]) {
        let shape = self.curves.iter_mut().find(|c| c.id == curve).map(|c| &mut c.shape);
        let (start, end) = match shape {
            Some(Shape::Line { start, end } | Shape::Arc { start, end, .. } | Shape::EllipseArc { start, end, .. }) => {
                (start, end)
            }
            Some(Shape::ControlSpline { points, .. }) => match &mut points[..] {
                [start, .., end] => (start, end),
                _ => return,
            },
            _ => return,
        };
        (*start, *end) = (from, to);
    }

    /// Removes those of them that are no longer used, here or `elsewhere`.
    pub fn forget_own_points(&mut self, elsewhere: impl Fn(&str) -> bool) {
        let on = |on: &[String], id: &str| on.iter().any(|x| x == id);
        let used = |id: &str| {
            self.curves.iter().any(|c| c.shape.points().iter().any(|p| *p == id))
                || self.constraints.iter().any(|c| on(&c.on, id))
                || self.dimensions.iter().any(|d| on(&d.on, id))
        };
        let gone = |p: &&Point| Sketch::is_own_point(&p.id) && !used(&p.id) && !elsewhere(&p.id);
        let gone: Vec<String> = self.points.iter().filter(gone).map(|p| p.id.clone()).collect();
        self.points.retain(|p| !gone.contains(&p.id));
    }

    /// Removes a curve or point with whatever depended on it.
    pub fn remove(&mut self, id: &str) {
        if self.curve(id).is_some_and(|c| c.projected.is_some()) {
            self.edges = Some(false);
        }
        for line in self.lines_of(id) {
            self.remove(&line);
        }
        let points: Vec<String> =
            self.curve(id).map(|c| c.shape.points().into_iter().cloned().collect()).unwrap_or_default();
        self.curves.retain(|c| c.id != id && !c.shape.points().iter().any(|p| *p == id));
        self.points.retain(|p| p.id != id);
        let used = |s: &Sketch, p: &String| s.curves.iter().any(|c| c.shape.points().contains(&p));
        let orphans: Vec<String> = points.into_iter().filter(|p| p != "p0" && !used(self, p)).collect();
        self.points.retain(|p| !orphans.contains(&p.id));
        let alive: Vec<String> =
            self.points.iter().map(|p| p.id.clone()).chain(self.curves.iter().map(|c| c.id.clone())).collect();
        self.constraints.retain(|c| c.id != id && c.on.iter().all(|x| alive.contains(x)));
        self.dimensions.retain(|d| d.value.name != id && d.on.iter().all(|x| alive.contains(x)));
    }
}

// --- solving -----------------------------------------------------------------------------------

/// How far from satisfied each rule is, as functions of the sketch's free numbers.
struct System {
    /// The coordinates of every point, then the radius of every circle.
    x: Vec<f64>,
    free: Vec<bool>,
    rows: Vec<Row>,
    /// Which way each dimension is drawn, where there is more than one.
    ways: Vec<Option<u8>>,
    /// The rows of the dimensions that change sides.
    leads: Vec<Lead>,
    /// Which way the lines run that something is measured from, while dimensions change sides. A line
    /// that shrinks through nothing runs the other way after that, and what is measured from it stays.
    ran: Vec<([usize; 2], V2)>,
    ropes: Vec<Rope>,
    /// How many of the rows only say what the curves are; they come first.
    shaped: usize,
    /// How many of the rows, the last ones, put a point on an ellipse or a spline.
    loose: usize,
    /// The numbers of those curves, which stay where they are when only such a point can move.
    held: Vec<usize>,
    /// The radii ellipses have now and the lengths of tangent handles, which they keep if they can.
    kept: Vec<Row>,
    /// Where points stay if they can.
    stay: Vec<Row>,
}

/// What a spline hangs on: the numbers of the first coordinates of its points and what pulls at its ends.
struct Rope {
    points: Vec<usize>,
    closed: bool,
    /// That of a control point spline.
    degree: Option<usize>,
    /// Those of one that follows an edge.
    knots: Vec<f64>,
    pulls: [Option<Tug>; 2],
}

#[derive(Clone, Copy)]
struct Tug {
    by: Guide,
    strength: f64,
}

/// What a spline is tangent to at its end.
#[derive(Clone, Copy)]
enum Guide {
    /// A line from the end they share to its other end.
    Line(usize, usize),
    /// The centre of an arc and the end they share, and whether the arc starts there.
    Arc(usize, usize, bool),
    /// The ends of a tangent handle.
    Handle(usize, usize),
}

impl Tug {
    fn now(self, at: &dyn Fn(usize) -> V2) -> Pull {
        let (along, strength) = match self.by {
            Guide::Line(a, b) => (at(b) - at(a), self.strength),
            Guide::Arc(c, p, starts) => ((at(p) - at(c)).left() * if starts { 1.0 } else { -1.0 }, self.strength),
            Guide::Handle(a, b) => (at(b) - at(a), self.strength * at(a).dist(at(b)) * 0.5),
        };
        Pull { along: along.unit() * strength.signum(), strength: strength.abs() }
    }
}

impl Rope {
    fn curve(&self, at: &dyn Fn(usize) -> V2) -> Result<NurbsCurve, KernelError> {
        let points: Vec<V2> = self.points.iter().map(|&i| at(i)).collect();
        let Some(degree) = self.degree else {
            return Fitted { points, closed: self.closed, ends: self.pulls.map(|p| p.map(|p| p.now(at))) }.curve();
        };
        let degree = degree.min(points.len() - 1);
        let mut knots = self.knots.clone();
        if knots.is_empty() {
            let spans = points.len() - degree;
            knots.extend(vec![0.0; degree]);
            knots.extend((0..=spans).map(|i| i as f64 / spans as f64));
            knots.extend(vec![1.0; degree]);
        }
        let weights = vec![1.0; points.len()];
        NurbsCurve::new(degree, knots, points.iter().map(|p| V3 { x: p.x, y: p.y, z: 0.0 }).collect(), weights)
    }

    fn numbers(&self) -> Vec<usize> {
        let guides = self.pulls.iter().flatten().flat_map(|p| match p.by {
            Guide::Line(a, b) | Guide::Arc(a, b, _) | Guide::Handle(a, b) => [a, b],
        });
        self.points.iter().copied().chain(guides).flat_map(|i| [i, i + 1]).collect()
    }
}

/// A measure that goes to the other side of nothing.
#[derive(Clone, Copy)]
struct Lead {
    row: usize,
    /// What measures it with a sign.
    by: Row,
    from: f64,
    to: f64,
}

#[derive(Clone, Copy)]
enum Row {
    /// Two values equal.
    Same(usize, usize),
    /// Distance between points, less a length.
    Distance(usize, usize, f64),
    /// How far a point is from another in one direction, less a length.
    Toward(usize, usize, V2, f64),
    /// Distance between two points equal to that between two others.
    EqualLength([usize; 4]),
    /// The difference of two values.
    Gap(usize, usize, f64),
    /// The cross or dot product of two directions, as the sine or cosine between them.
    Across([usize; 4]),
    Along([usize; 4]),
    /// A point's signed distance from the line through two others.
    OffLine {
        p: usize,
        a: usize,
        b: usize,
        d: f64,
    },
    /// A point's distance from a centre equal to a radius (a value, or another point's distance).
    OnCircle {
        p: usize,
        c: usize,
        r: Size,
    },
    /// A line at a radius from a centre.
    TouchLine {
        c: usize,
        a: usize,
        b: usize,
        r: Size,
        side: f64,
    },
    /// A number as it is.
    At(usize, f64),
    /// Two circles touching: outside (`side` 1) or one within the other (-1).
    TouchCircle {
        c: usize,
        r: Size,
        d: usize,
        s: Size,
        side: f64,
    },
    SameSize(Size, Size),
    Size(Size, f64),
    /// One coordinate of a point halfway between two others.
    Middle(usize, usize, usize),
    /// The angle from one direction to another, less an amount.
    Angle([usize; 4], f64),
    /// The same between two lines, whichever way they run by now.
    Turn([usize; 4], f64),
    /// One coordinate, the first or the second, of an end of an ellipse's axes.
    Vertex(usize, Round, usize, usize),
    OnOval(usize, Round),
    OnSpline(usize, usize),
    /// A line at an ellipse, on one `side` of it.
    OvalLine {
        o: Round,
        a: usize,
        b: usize,
        side: f64,
    },
    /// A circle at an ellipse: beside it (-1), within it (1) or round it (0).
    OvalCircle {
        o: Round,
        c: usize,
        r: Size,
        side: f64,
    },
    /// An ellipse at a point of it runs along a direction, or across it.
    OvalRuns {
        o: Round,
        p: usize,
        a: usize,
        b: usize,
        across: bool,
    },
    /// The first axes of two ellipses mirrored in a line.
    OvalMirror(Round, Round, usize, usize),
}

/// The numbers of an ellipse: its centre's first coordinate, and the first of its axis and other radius.
#[derive(Clone, Copy)]
struct Round {
    c: usize,
    v: usize,
}

impl Row {
    /// The same measure, less another amount.
    fn less(self, d: f64) -> Row {
        match self {
            Row::Toward(a, b, way, _) => Row::Toward(a, b, way, d),
            Row::Gap(i, j, _) => Row::Gap(i, j, d),
            Row::OffLine { p, a, b, .. } => Row::OffLine { p, a, b, d },
            other => other,
        }
    }
}

#[derive(Clone, Copy)]
enum Size {
    /// A radius that is itself one of the numbers.
    Value(usize),
    /// The distance from a centre to a point of an arc.
    Reach(usize, usize),
    /// The length of an ellipse's axis.
    Long(usize),
    /// The other radius of an ellipse, which is below zero with its axis on the right.
    Across(usize),
}

/// Why a sketch cannot be solved.
enum Unsolved {
    /// How far it is off at the best.
    Off(f64),
    /// A curve would have to go to a point that stays, and how Fusion moves it there is not known.
    Held,
}

/// Why a sketch cannot be drawn, and what helps if that is known.
#[derive(Debug)]
pub struct Unmet {
    pub error: ModelError,
    pub hint: Option<&'static str>,
}

impl Unmet {
    fn unknown(what: &str, hint: &'static str) -> Unmet {
        Unmet { error: ModelError::needs_fusion(what), hint: Some(hint) }
    }
}

impl From<ModelError> for Unmet {
    fn from(error: ModelError) -> Unmet {
        Unmet { error, hint: None }
    }
}

impl System {
    fn p(&self, i: usize) -> V2 {
        v2(self.x[i], self.x[i + 1])
    }

    fn size(&self, s: Size) -> f64 {
        match s {
            Size::Value(i) => self.x[i],
            Size::Across(i) => self.x[i].abs(),
            Size::Reach(c, p) => self.p(c).dist(self.p(p)),
            Size::Long(v) => self.p(v).len(),
        }
    }

    fn oval(&self, o: Round) -> Oval {
        Oval { c: self.p(o.c), major: self.p(o.v), minor: self.x[o.v + 2], start: 0.0, sweep: TAU }
    }

    /// The direction of a line, as it was before it came to run the other way.
    fn along(&self, a: usize, b: usize) -> V2 {
        let now = (self.p(b) - self.p(a)).unit();
        let turned = self.ran.iter().any(|(on, was)| *on == [a, b] && now.dot(*was) < 0.0);
        if turned { -now } else { now }
    }

    fn off_line(&self, p: usize, a: usize, b: usize) -> f64 {
        self.along(a, b).cross(self.p(p) - self.p(a))
    }

    fn residual(&self, row: &Row) -> f64 {
        let dir = |a: usize, b: usize| (self.p(b) - self.p(a)).unit();
        match *row {
            Row::Same(i, j) => self.x[i] - self.x[j],
            Row::At(i, at) => self.x[i] - at,
            Row::Distance(a, b, d) => self.p(a).dist(self.p(b)) - d,
            Row::Toward(a, b, way, d) => (self.p(b) - self.p(a)).dot(way) - d,
            Row::EqualLength([a, b, c, d]) => self.p(a).dist(self.p(b)) - self.p(c).dist(self.p(d)),
            Row::Gap(i, j, d) => self.x[j] - self.x[i] - d,
            Row::Across([a, b, c, d]) => dir(a, b).cross(dir(c, d)),
            Row::Along([a, b, c, d]) => dir(a, b).dot(dir(c, d)),
            Row::OffLine { p, a, b, d } => self.off_line(p, a, b) - d,
            Row::OnCircle { p, c, r } => self.p(p).dist(self.p(c)) - self.size(r),
            Row::TouchLine { c, a, b, r, side } => self.off_line(c, a, b) * side - self.size(r),
            Row::TouchCircle { c, r, d, s, side } => {
                let gap = self.p(c).dist(self.p(d));
                if side > 0.0 { gap - self.size(r) - self.size(s) } else { gap - (self.size(r) - self.size(s)).abs() }
            }
            Row::SameSize(r, s) => self.size(r) - self.size(s),
            Row::Size(r, d) => self.size(r) - d,
            Row::Middle(m, a, b) => self.x[m] - 0.5 * (self.x[a] + self.x[b]),
            Row::Angle([a, b, c, d], angle) => {
                let turn = dir(c, d).angle() - dir(a, b).angle() - angle;
                turn - (turn / TAU).round() * TAU
            }
            Row::Turn([a, b, c, d], angle) => {
                let turn = self.along(c, d).angle() - self.along(a, b).angle() - angle;
                turn - (turn / TAU).round() * TAU
            }
            Row::Vertex(p, o, end, axis) => {
                let oval = self.oval(o);
                let at = self.p(p)
                    - match end {
                        0 => oval.c - oval.major,
                        1 => oval.c + oval.major,
                        2 => oval.c + oval.across(),
                        _ => oval.c - oval.across(),
                    };
                if axis == 0 { at.x } else { at.y }
            }
            Row::OnOval(p, _) | Row::OnSpline(p, _) => self.under(row).map_or(1.0, |curve| curve.off(self.p(p))),
            Row::OvalLine { o, a, b, side } => {
                self.off_line(o.c, a, b) * side - self.oval(o).reach(self.along(a, b).left())
            }
            Row::OvalCircle { o, c, r, side } => {
                let (oval, centre) = (Drawn::Oval(self.oval(o)), self.p(c));
                if side == 0.0 {
                    oval.at(oval.furthest(centre)).dist(centre) - self.size(r)
                } else {
                    oval.off(centre) * side * self.x[o.v + 2].signum() - self.size(r)
                }
            }
            Row::OvalRuns { o, p, a, b, across } => {
                let oval = self.oval(o);
                let run = Drawn::Oval(oval).run(oval.angle(self.p(p)) / TAU);
                if across { run.dot(dir(a, b)) } else { run.cross(dir(a, b)) }
            }
            Row::OvalMirror(o, q, a, b) => {
                let (u, along) = (self.p(o.v).unit(), dir(a, b));
                (along * (2.0 * u.dot(along)) - u).cross(self.p(q.v).unit())
            }
        }
    }

    fn touches(&self, row: &Row) -> Vec<usize> {
        let mut out = Vec::with_capacity(8);
        let mut point = |i: usize| out.extend([i, i + 1]);
        let mut sizes = Vec::new();
        let mut oval = |o: &Round| sizes.extend([Size::Long(o.v), Size::Across(o.v + 2), Size::Long(o.c)]);
        match row {
            Row::Same(i, j) | Row::Gap(i, j, _) => return vec![*i, *j],
            Row::At(i, _) => return vec![*i],
            Row::Middle(m, a, b) => return vec![*m, *a, *b],
            Row::Distance(a, b, _) | Row::Toward(a, b, ..) => [a, b].into_iter().for_each(|i| point(*i)),
            Row::EqualLength(p) | Row::Across(p) | Row::Along(p) | Row::Angle(p, _) | Row::Turn(p, _) => {
                p.iter().for_each(|i| point(*i));
            }
            Row::OffLine { p, a, b, .. } => [p, a, b].into_iter().for_each(|i| point(*i)),
            Row::OnCircle { p, c, r } => {
                point(*p);
                point(*c);
                sizes.push(*r);
            }
            Row::TouchLine { c, a, b, r, .. } => {
                [c, a, b].into_iter().for_each(|i| point(*i));
                sizes.push(*r);
            }
            Row::TouchCircle { c, r, d, s, .. } => {
                point(*c);
                point(*d);
                sizes.extend([*r, *s]);
            }
            Row::SameSize(r, s) => sizes.extend([*r, *s]),
            Row::Size(r, _) => sizes.push(*r),
            Row::Vertex(p, o, ..) | Row::OnOval(p, o) => {
                point(*p);
                oval(o);
            }
            Row::OnSpline(p, i) => {
                point(*p);
                out.extend(self.ropes[*i].numbers());
            }
            Row::OvalLine { o, a, b, .. } => {
                [a, b].into_iter().for_each(|i| point(*i));
                oval(o);
            }
            Row::OvalCircle { o, c, r, .. } => {
                point(*c);
                oval(o);
                sizes.push(*r);
            }
            Row::OvalRuns { o, p, a, b, .. } => {
                [p, a, b].into_iter().for_each(|i| point(*i));
                oval(o);
            }
            Row::OvalMirror(o, q, a, b) => {
                [a, b].into_iter().for_each(|i| point(*i));
                oval(o);
                oval(q);
            }
        }
        for size in sizes {
            match size {
                Size::Value(i) | Size::Across(i) => out.push(i),
                Size::Reach(c, p) => out.extend([c, c + 1, p, p + 1]),
                Size::Long(v) => out.extend([v, v + 1]),
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The derivatives of a row by the free numbers it depends on.
    fn gradient(&mut self, row: usize) -> Vec<(usize, f64)> {
        let rows = std::mem::take(&mut self.rows);
        let mut out = Vec::new();
        for i in self.touches(&rows[row]) {
            if !self.free[i] {
                continue;
            }
            let (before, h) = (self.x[i], 1e-6);
            self.x[i] = before + h;
            let up = self.residual(&rows[row]);
            self.x[i] = before - h;
            let down = self.residual(&rows[row]);
            self.x[i] = before;
            let slope = (up - down) / (2.0 * h);
            if slope.abs() > 1e-9 {
                out.push((i, slope));
            }
        }
        self.rows = rows;
        out
    }

    /// Moves the free numbers as little as possible to satisfy every row.
    fn solve(&mut self) -> Result<(), f64> {
        let m = self.rows.len();
        let mut worst = f64::MAX;
        for _ in 0..80 {
            let r: Vec<f64> = self.rows.iter().map(|row| self.residual(row)).collect();
            worst = r.iter().fold(0.0, |w: f64, v| w.max(v.abs()));
            if worst < 1e-12 {
                return Ok(());
            }
            let jacobian: Vec<Vec<(usize, f64)>> = (0..m).map(|i| self.gradient(i)).collect();
            let step = smallest_step(&jacobian, &r, self.x.len());
            // Never leap: a long step from far away lands in another solution.
            let longest = step.iter().fold(0.0, |w: f64, v| w.max(v.abs()));
            let reach = self.x.iter().fold(1.0, |w: f64, v| w.max(v.abs()));
            let mut scale = (reach / longest.max(1e-300)).min(1.0);
            let before = self.x.clone();
            let size = |s: &System| s.rows.iter().map(|row| s.residual(row).powi(2)).sum::<f64>();
            let start: f64 = r.iter().map(|v| v * v).sum();
            for _ in 0..12 {
                for (x, (b, d)) in self.x.iter_mut().zip(before.iter().zip(&step)) {
                    *x = b + d * scale;
                }
                if size(self) < start || start < 1e-22 {
                    break;
                }
                scale *= 0.5;
            }
            if longest * scale < 1e-15 {
                break;
            }
        }
        if worst < 1e-9 { Ok(()) } else { Err(worst) }
    }

    /// Solves for everything. An ellipse keeps its radii and a handle its length if they can, and what
    /// has to stay stays if it can. Then the points on ellipses and splines go to the curves, which stay.
    fn settle(&mut self) -> Result<(), Unsolved> {
        let (all, leads, before) = (self.rows.len(), self.leads.clone(), self.x.clone());
        let points = self.rows.split_off(all - self.loose);
        let own = self.rows.len();
        let kept: Vec<Row> = self.kept.iter().chain(&self.stay).copied().collect();
        let mut stages = vec![kept.len(), self.kept.len(), 0];
        stages.dedup();
        let mut done = Ok(());
        for with in stages {
            (self.x, self.leads) = (before.clone(), leads.clone());
            self.rows.truncate(own);
            self.rows.extend(&kept[..with]);
            done = self.approach().and_then(|()| self.solve());
            if done.is_ok() {
                break;
            }
        }
        self.rows.truncate(own);
        done.map_err(Unsolved::Off)?;
        if points.is_empty() {
            return Ok(());
        }
        self.rows.extend(&points);
        let (before, free) = (self.x.clone(), self.free.clone());
        self.held.iter().for_each(|&i| self.free[i] = false);
        // One that nothing else holds goes straight there.
        let alone =
            |s: &System, p: usize| s.free[p] && s.rows.iter().filter(|row| s.touches(row).contains(&p)).count() == 1;
        let land = |s: &mut System, which: &dyn Fn(&System, usize) -> bool| {
            for row in &points {
                if let Row::OnOval(p, _) | Row::OnSpline(p, _) = *row
                    && which(s, p)
                    && let Some(curve) = s.under(row)
                {
                    let at = curve.at(curve.nearest(s.p(p)));
                    // One that is there already would only lose its last digit.
                    if at.dist(s.p(p)) > 1e-12 {
                        (s.x[p], s.x[p + 1]) = (at.x, at.y);
                    }
                }
            }
        };
        land(self, &alone);
        let mut done = self.solve();
        if done.is_err() {
            self.x = before;
            land(self, &|s, p| s.free[p]);
            done = self.solve();
        }
        self.free = free;
        done.map_err(|_| Unsolved::Held)
    }

    /// The curve that a row has a point on.
    fn under(&self, row: &Row) -> Option<Drawn> {
        match *row {
            Row::OnOval(_, o) => Some(Drawn::Oval(self.oval(o))),
            Row::OnSpline(_, i) => self.ropes[i].curve(&|i| self.p(i)).ok().map(Drawn::Spline),
            _ => None,
        }
    }

    /// Whether an ellipse can still move or turn with the radii it has.
    fn drifts(&mut self, o: Round) -> bool {
        let (own, free) = (self.rows.len(), self.free.clone());
        self.rows.extend([Row::Size(Size::Long(o.v), 0.0), Row::Size(Size::Across(o.v + 2), 0.0)]);
        let left = |s: &mut System| s.free.iter().filter(|f| **f).count() - s.rank();
        let all = left(self);
        for i in [o.c, o.c + 1, o.v, o.v + 1] {
            self.free[i] = false;
        }
        let without = left(self);
        self.rows.truncate(own);
        self.free = free;
        all > without
    }

    /// Goes where the numbers have to change sides or turn far, bit by bit, before `solve` does the
    /// rest: in one go a line that turns flies off, or shrinks to nothing.
    fn approach(&mut self) -> Result<(), f64> {
        for row in 0..self.rows.len() {
            // In the middle of a circle every way out is as long. Fusion goes to the left.
            if let Row::OnCircle { p, c, r } = self.rows[row]
                && p != c
                && self.free[p]
                && self.p(p).dist(self.p(c)) < 1e-9
                && self.size(r) > 1e-6
            {
                self.x[p] = self.x[c] - self.size(r);
            }
        }
        let meant = self.rows.clone();
        let turns: Vec<(usize, [usize; 4], f64, f64)> = meant
            .iter()
            .enumerate()
            .filter_map(|(i, row)| match row {
                Row::Turn(on, to) => Some((i, *on, *to, self.residual(row))),
                _ => None,
            })
            .collect();
        let leads = std::mem::take(&mut self.leads);
        if !leads.is_empty() {
            self.look();
            // Close to nothing first, then over it in one leap: with no length there is no direction.
            let near = |l: &Lead| l.from.abs().min(l.to.abs()).min(1.0) * 0.25;
            let stages: [&dyn Fn(&Lead) -> f64; 3] =
                [&|l| near(l).copysign(l.from), &|l| near(l).copysign(l.to), &|l| l.to];
            for at in stages {
                for &(i, on, to, left) in &turns {
                    self.rows[i] = Row::Turn(on, to + left);
                }
                for l in &leads {
                    self.rows[l.row] = l.by.less(at(l));
                }
                self.solve()?;
                self.look();
            }
        }
        let parts = (turns.iter().fold(0.0, |far: f64, t| far.max(t.3.abs())) / 0.3).ceil() as u32;
        for done in (1..parts).map(|i| f64::from(i) / f64::from(parts)) {
            self.rows.clone_from(&meant);
            for &(i, on, to, left) in &turns {
                self.rows[i] = Row::Turn(on, to + left * (1.0 - done));
            }
            let before = self.x.clone();
            if self.solve().is_err() {
                self.x = before;
            }
            if !leads.is_empty() {
                self.look();
            }
        }
        self.rows = meant;
        Ok(())
    }

    /// Takes in which way the lines run now.
    fn look(&mut self) {
        let mut ran: Vec<([usize; 2], V2)> = Vec::new();
        for row in &self.rows {
            let lines = match *row {
                Row::OffLine { a, b, .. } | Row::TouchLine { a, b, .. } | Row::OvalLine { a, b, .. } => [[a, b]; 2],
                Row::Turn([a, b, c, d], _) => [[a, b], [c, d]],
                _ => continue,
            };
            for [a, b] in lines {
                if !ran.iter().any(|(on, _)| *on == [a, b]) {
                    ran.push(([a, b], self.along(a, b)));
                }
            }
        }
        self.ran = ran;
    }

    /// Whether a line runs the other way than it did.
    fn turned(&self, a: usize, b: usize) -> bool {
        self.along(a, b).dot(self.p(b) - self.p(a)) < 0.0
    }

    /// How many of the rows say something the others do not.
    fn rank(&mut self) -> usize {
        let rows: Vec<Vec<(usize, f64)>> = (0..self.rows.len()).map(|i| self.gradient(i)).collect();
        let n = self.x.len();
        let mut basis: Vec<Vec<f64>> = Vec::new();
        for row in rows {
            let mut v = vec![0.0; n];
            row.iter().for_each(|&(i, d)| v[i] = d);
            let whole = norm(&v);
            for _ in 0..2 {
                for b in &basis {
                    let k: f64 = b.iter().zip(&v).map(|(a, c)| a * c).sum();
                    v.iter_mut().zip(b).for_each(|(x, y)| *x -= k * y);
                }
            }
            let left = norm(&v);
            if left > 1e-6 * whole.max(1e-6) {
                v.iter_mut().for_each(|x| *x /= left);
                basis.push(v);
            }
        }
        basis.len()
    }
}

fn norm(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// The shortest `d` with `J d = -r`, leaving out rows that repeat others: solves `J Jᵀ y = -r` by
/// elimination with full pivoting.
fn smallest_step(jacobian: &[Vec<(usize, f64)>], r: &[f64], n: usize) -> Vec<f64> {
    let m = jacobian.len();
    let mut columns: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for (i, row) in jacobian.iter().enumerate() {
        for &(j, v) in row {
            columns[j].push((i, v));
        }
    }
    let mut a = vec![0.0; m * m];
    for column in &columns {
        for &(i, v) in column {
            for &(k, w) in column {
                a[i * m + k] += v * w;
            }
        }
    }
    let mut b: Vec<f64> = r.iter().map(|v| -v).collect();
    let biggest = (0..m).map(|i| a[i * m + i]).fold(0.0, f64::max);
    let mut order: Vec<usize> = Vec::new();
    let mut left: Vec<usize> = (0..m).collect();
    while let Some(k) = (0..left.len()).max_by(|&p, &q| a[left[p] * m + left[p]].total_cmp(&a[left[q] * m + left[q]])) {
        let p = left[k];
        let pivot = a[p * m + p];
        if pivot <= biggest * 1e-13 || pivot <= 0.0 {
            break;
        }
        left.swap_remove(k);
        for &i in &left {
            let f = a[i * m + p] / pivot;
            if f != 0.0 {
                for &j in &left {
                    a[i * m + j] -= f * a[p * m + j];
                }
                b[i] -= f * b[p];
            }
        }
        order.push(p);
    }
    let mut y = vec![0.0; m];
    for (at, &p) in order.iter().enumerate().rev() {
        let sum: f64 = order[at + 1..].iter().map(|&q| a[p * m + q] * y[q]).sum();
        y[p] = (b[p] - sum) / a[p * m + p];
    }
    columns.iter().map(|column| column.iter().map(|&(i, v)| v * y[i]).sum()).collect()
}

impl Sketch {
    /// The numbers and equations of the sketch. `values` are the dimensions', in order.
    fn system(&self, values: &[f64]) -> Result<System, String> {
        let mut x = Vec::new();
        let mut free = Vec::new();
        let held: BTreeSet<&String> =
            self.curves.iter().filter(|c| c.is_held()).flat_map(|c| c.shape.points()).collect();
        for p in &self.points {
            x.extend(p.at);
            let loose = !p.fixed && !held.contains(&p.id);
            free.extend([loose, loose]);
        }
        let mut radii = Vec::new();
        for c in &self.curves {
            match c.shape {
                Shape::Circle { radius, .. } => {
                    radii.push((c.id.as_str(), x.len()));
                    x.push(radius);
                    free.push(!c.is_held());
                }
                Shape::Ellipse { major, minor, .. } | Shape::EllipseArc { major, minor, .. } => {
                    radii.push((c.id.as_str(), x.len()));
                    x.extend([major[0], major[1], minor]);
                    free.extend([!c.is_held(); 3]);
                }
                _ => {}
            }
        }
        let mut s = System {
            x,
            free,
            rows: Vec::new(),
            ways: Vec::new(),
            leads: Vec::new(),
            ran: Vec::new(),
            ropes: Vec::new(),
            shaped: 0,
            loose: 0,
            held: Vec::new(),
            kept: Vec::new(),
            stay: Vec::new(),
        };
        let point = |id: &str| self.number(id);
        let need = |id: &str| point(id).ok_or_else(|| format!("There is no point '{id}' in the sketch."));
        let line = |id: &str| -> Result<(usize, usize), String> {
            match self.curve(id).map(|c| &c.shape) {
                Some(Shape::Line { start, end }) => Ok((need(start)?, need(end)?)),
                _ => Err(format!("'{id}' is not a line of the sketch.")),
            }
        };
        let round = |id: &str| -> Result<(usize, Size), String> {
            match self.curve(id).map(|c| &c.shape) {
                Some(Shape::Circle { centre, .. }) => {
                    let r = radii.iter().find(|(c, _)| *c == id).map_or(0, |(_, i)| *i);
                    Ok((need(centre)?, Size::Value(r)))
                }
                Some(Shape::Arc { centre, start, .. }) => {
                    let c = need(centre)?;
                    Ok((c, Size::Reach(c, need(start)?)))
                }
                _ => Err(format!("'{id}' is not a circle or an arc of the sketch.")),
            }
        };
        let is_line = |id: &str| line(id).is_ok();
        let is_spline = |id: &str| self.curve(id).is_some_and(|c| c.shape.is_spline());
        let oval = |id: &str| match self.curve(id).map(|c| &c.shape) {
            Some(Shape::Ellipse { centre, .. } | Shape::EllipseArc { centre, .. }) => {
                let v = radii.iter().find(|(c, _)| *c == id).map(|(_, i)| *i)?;
                Some(Round { c: point(centre)?, v })
            }
            _ => None,
        };
        let mut rows = Vec::new();
        for c in &self.curves {
            // One that is held fits its points as it is.
            if c.fixed || (c.projected.is_some() && c.shape.is_free()) {
                continue;
            }
            match &c.shape {
                Shape::Arc { centre, start, end } => rows.push(Row::SameSize(
                    Size::Reach(need(centre)?, need(start)?),
                    Size::Reach(need(centre)?, need(end)?),
                )),
                Shape::Ellipse { ends, .. } => {
                    let o = oval(&c.id).ok_or("The ellipse has lost its centre.")?;
                    for (i, end) in ends.iter().enumerate() {
                        let p = need(end)?;
                        rows.extend([Row::Vertex(p, o, i, 0), Row::Vertex(p, o, i, 1)]);
                    }
                }
                Shape::EllipseArc { start, end, .. } => {
                    let o = oval(&c.id).ok_or("The elliptical arc has lost its centre.")?;
                    rows.extend([Row::OnOval(need(start)?, o), Row::OnOval(need(end)?, o)]);
                }
                _ => {}
            }
            if let Some(o) = oval(&c.id) {
                let ends = if let Shape::Ellipse { ends, .. } = &c.shape { &ends[..] } else { &[] };
                let measured = |m: Measure| {
                    let axis = ends.chunks(2).nth(usize::from(m == Measure::MinorRadius));
                    let across = |d: &Dimension| axis.is_some_and(|ends| ends.iter().all(|end| d.on.contains(end)));
                    self.dimensions.iter().any(|d| (d.measure == m && d.on.contains(&c.id)) || across(d))
                };
                // A dimension from end to end of an axis moves the centre, and not the end it begins at.
                let from = self
                    .dimensions
                    .iter()
                    .filter(|d| ends.chunks(2).any(|axis| axis.iter().all(|end| d.on.contains(end))));
                for p in from.filter_map(|d| point(&d.on[0])) {
                    s.stay.extend([p, p + 1].map(|i| Row::At(i, s.x[i])));
                }
                let sizes = [(Size::Long(o.v), Measure::MajorRadius), (Size::Across(o.v + 2), Measure::MinorRadius)];
                let kept = sizes.into_iter().filter(|(_, m)| !measured(*m)).map(|(r, _)| Row::Size(r, s.size(r)));
                s.kept.extend(kept.collect::<Vec<_>>());
            }
        }
        s.shaped = rows.len();
        let mut loose = Vec::new();
        for c in &self.constraints {
            let on: Vec<&str> = c.on.iter().map(String::as_str).collect();
            let pair =
                |rows: &mut Vec<Row>, a: usize, b: usize| rows.extend([Row::Same(a, b), Row::Same(a + 1, b + 1)]);
            match (c.rule, on.as_slice()) {
                (Rule::Coincident, [p, q]) => match (point(p), point(q)) {
                    (Some(p), Some(q)) => pair(&mut rows, p, q),
                    (Some(p), None) if is_line(q) => {
                        let (a, b) = line(q)?;
                        rows.push(Row::OffLine { p, a, b, d: 0.0 });
                    }
                    (Some(p), None) if oval(q).is_some() || is_spline(q) => {
                        if let Some(o) = oval(q) {
                            loose.push(Row::OnOval(p, o));
                            s.held.extend([o.c, o.c + 1, o.v, o.v + 1, o.v + 2]);
                        } else {
                            let rope =
                                self.curve(q).and_then(|c| self.rope_of(c)).ok_or("The spline has lost a point.")?;
                            loose.push(Row::OnSpline(p, s.ropes.len()));
                            s.held.extend(rope.numbers());
                            s.ropes.push(rope);
                        }
                    }
                    (Some(p), None) => {
                        let (c, r) = round(q)?;
                        rows.push(Row::OnCircle { p, c, r });
                    }
                    _ => return Err("A coincident constraint needs a point first.".into()),
                },
                (Rule::Horizontal, [l]) => {
                    let (a, b) = line(l)?;
                    rows.push(Row::Same(a + 1, b + 1));
                }
                (Rule::Vertical, [l]) => {
                    let (a, b) = line(l)?;
                    rows.push(Row::Same(a, b));
                }
                (Rule::LevelPoints, [p, q]) => rows.push(Row::Same(need(p)? + 1, need(q)? + 1)),
                (Rule::PlumbPoints, [p, q]) => rows.push(Row::Same(need(p)?, need(q)?)),
                (Rule::Parallel, [k, l]) => {
                    let ((a, b), (c, d)) = (line(k)?, line(l)?);
                    rows.push(Row::Across([a, b, c, d]));
                }
                (Rule::Perpendicular, [k, l]) => {
                    let ((a, b), (c, d)) = (line(k)?, line(l)?);
                    rows.push(Row::Along([a, b, c, d]));
                }
                (Rule::Collinear, [k, l]) => {
                    let ((a, b), (c, d)) = (line(k)?, line(l)?);
                    rows.extend([Row::OffLine { p: c, a, b, d: 0.0 }, Row::OffLine { p: d, a, b, d: 0.0 }]);
                }
                // The spline follows the other: see `Rope`.
                (Rule::Tangent, [k, l]) if is_spline(k) || is_spline(l) => {}
                (Rule::Handle, [p, l, _]) => {
                    let (p, (a, b)) = (need(p)?, line(l)?);
                    let on = |id: &String| [Some(a), Some(b)].contains(&point(id));
                    if !self.dimensions.iter().any(|d| d.on.iter().all(on)) {
                        s.kept.push(Row::Distance(a, b, s.p(a).dist(s.p(b))));
                    }
                    rows.extend([Row::Middle(p, a, b), Row::Middle(p + 1, a + 1, b + 1)]);
                }
                (Rule::Tangent, &[k, l]) if oval(k).is_some() != oval(l).is_some() => {
                    let (o, ellipse, other) = match (oval(k), oval(l)) {
                        (Some(o), _) => (o, k, l),
                        (_, o) => (o.ok_or("An ellipse has lost its centre.")?, l, k),
                    };
                    let ends = |id: &str| self.curve(id).and_then(|c| c.shape.ends()).into_iter().flatten();
                    let shared = ends(ellipse).find(|p| ends(other).any(|q| q == *p)).and_then(|p| point(p));
                    rows.push(match (shared, line(other)) {
                        (Some(p), Ok((a, b))) => Row::OvalRuns { o, p, a, b, across: false },
                        (Some(p), Err(_)) => Row::OvalRuns { o, p, a: round(other)?.0, b: p, across: true },
                        (None, Ok((a, b))) => {
                            let side = if s.off_line(o.c, a, b) < 0.0 { -1.0 } else { 1.0 };
                            Row::OvalLine { o, a, b, side }
                        }
                        (None, Err(_)) => {
                            let (c, r) = round(other)?;
                            let inside = Drawn::Oval(s.oval(o)).off(s.p(c)) * s.oval(o).minor > 0.0;
                            // As it is drawn now: round all of the ellipse, or else at its near side.
                            let ways = [if inside { 1.0 } else { -1.0 }, 0.0];
                            let rows = ways.map(|side| Row::OvalCircle { o, c, r, side });
                            let miss = rows.map(|row| s.residual(&row).abs());
                            rows[usize::from(miss[1] < miss[0])]
                        }
                    });
                }
                (Rule::Tangent, [k, l]) => {
                    let (k, l) = if is_line(l) { (l, k) } else { (k, l) };
                    let ends = |id: &str| match self.curve(id).map(|c| &c.shape) {
                        Some(Shape::Line { start, end } | Shape::Arc { start, end, .. }) => vec![start, end],
                        _ => Vec::new(),
                    };
                    let shared = ends(k).into_iter().find(|p| ends(l).contains(p)).and_then(|p| point(p));
                    if let Some(p) = shared {
                        // Square to the arc's radius there. That they touch says nothing: they meet.
                        let c = round(l)?.0;
                        rows.push(if is_line(k) {
                            let (a, b) = line(k)?;
                            Row::Along([c, p, a, b])
                        } else {
                            Row::Across([c, p, round(k)?.0, p])
                        });
                    } else if is_line(k) {
                        let ((a, b), (c, r)) = (line(k)?, round(l)?);
                        let side = if s.off_line(c, a, b) < 0.0 { -1.0 } else { 1.0 };
                        rows.push(Row::TouchLine { c, a, b, r, side });
                    } else {
                        let ((c, r), (d, t)) = (round(k)?, round(l)?);
                        let gap = s.p(c).dist(s.p(d));
                        let side = if gap > s.size(r).max(s.size(t)) { 1.0 } else { -1.0 };
                        rows.push(Row::TouchCircle { c, r, d, s: t, side });
                    }
                }
                (Rule::Equal, [k, l]) => {
                    if is_line(k) {
                        let ((a, b), (c, d)) = (line(k)?, line(l)?);
                        rows.push(Row::EqualLength([a, b, c, d]));
                    } else {
                        rows.push(Row::SameSize(round(k)?.1, round(l)?.1));
                    }
                }
                (Rule::Concentric, [k, l]) => {
                    let centre = |id: &str| oval(id).map_or_else(|| round(id).map(|r| r.0), |o| Ok(o.c));
                    pair(&mut rows, centre(k)?, centre(l)?);
                }
                (Rule::Midpoint, [p, l]) => {
                    let (p, (a, b)) = (need(p)?, line(l)?);
                    rows.extend([Row::Middle(p, a, b), Row::Middle(p + 1, a + 1, b + 1)]);
                }
                (Rule::Polygon, corners) if corners.len() > 2 => {
                    let ids = corners.iter().map(|id| need(id)).collect::<Result<Vec<_>, _>>()?;
                    let n = ids.len();
                    let side = |i: usize| [ids[i % n], ids[(i + 1) % n]];
                    for i in 1..n {
                        let ([a, b], [c, d]) = (side(i - 1), side(i));
                        rows.push(Row::EqualLength([a, b, c, d]));
                        // The last two corners follow from the others.
                        if i < n - 2 {
                            rows.push(Row::Angle([a, b, c, d], TAU / n as f64));
                        }
                    }
                }
                (Rule::Symmetry, [p, q, l]) => {
                    let (a, b) = line(l)?;
                    let mut mirror = |p: usize, q: usize| {
                        rows.push(Row::Along([p, q, a, b]));
                        // Equal and opposite distances from the line.
                        rows.push(Row::EqualLength([p, a, q, a]));
                    };
                    match (point(p), point(q)) {
                        (Some(p), Some(q)) => mirror(p, q),
                        _ if is_line(p) => {
                            let ((a1, b1), (a2, b2)) = (line(p)?, line(q)?);
                            mirror(a1, a2);
                            mirror(b1, b2);
                        }
                        _ if let (Some(o), Some(q)) = (oval(p), oval(q)) => {
                            mirror(o.c, q.c);
                            rows.push(Row::OvalMirror(o, q, a, b));
                            rows.push(Row::SameSize(Size::Long(o.v), Size::Long(q.v)));
                            rows.push(Row::SameSize(Size::Across(o.v + 2), Size::Across(q.v + 2)));
                        }
                        _ if is_spline(p) && is_spline(q) => {
                            let ends = |id: &str| -> Result<Vec<usize>, String> {
                                let ids = self.curve(id).map_or_else(Vec::new, |c| c.shape.points());
                                ids.into_iter().map(|p| need(p)).collect()
                            };
                            let (one, mut two) = (ends(p)?, ends(q)?);
                            if one.len() != two.len() {
                                return Err("Only splines with as many points can be mirrored in a line.".into());
                            }
                            let (o, u) = (s.p(a), (s.p(b) - s.p(a)).unit());
                            let image = |i: usize| {
                                let d = s.p(i) - o;
                                o + u * (2.0 * d.dot(u)) - d
                            };
                            let miss = |two: &[usize]| -> f64 {
                                one.iter().zip(two).map(|(p, q)| image(*p).dist(s.p(*q))).sum()
                            };
                            let back: Vec<usize> = two.iter().rev().copied().collect();
                            if miss(&back) < miss(&two) {
                                two = back;
                            }
                            one.into_iter().zip(two).for_each(|(p, q)| mirror(p, q));
                        }
                        _ => {
                            let ((c, r), (d, t)) = (round(p)?, round(q)?);
                            mirror(c, d);
                            rows.push(Row::SameSize(r, t));
                        }
                    }
                }
                _ => return Err(format!("A {:?} constraint does not fit {:?}.", c.rule, c.on)),
            }
        }
        let (mut settled, mut leads) = (Vec::with_capacity(self.dimensions.len()), Vec::new());
        for (d, &value) in self.dimensions.iter().zip(values) {
            let on: Vec<&str> = d.on.iter().map(String::as_str).collect();
            let mut way = None;
            // The way that is meant, or else the one the sketch is drawn in.
            let mut meant = |ways: &[Row]| {
                let miss = |i: &usize| s.residual(&ways[*i]).abs();
                let nearest = || (0..ways.len()).min_by(|i, j| miss(i).total_cmp(&miss(j))).unwrap_or(0);
                let i = d.way.map(usize::from).filter(|i| *i < ways.len()).unwrap_or_else(nearest);
                way = Some(i as u8);
                ways[i]
            };
            let mut lead = |row: usize, by: Row, to: f64| {
                let from = s.residual(&by.less(0.0));
                if from * to < 0.0 && from.abs() > 1e-9 {
                    leads.push(Lead { row, by, from, to });
                }
            };
            match (d.measure, on.as_slice()) {
                (Measure::Distance, [p, q]) => {
                    let (p, q, below) = (need(p)?, need(q)?, u8::from(value < 0.0));
                    let gap = s.p(q) - s.p(p);
                    if gap.len() < 1e-9 {
                        // Any direction will do that is not across one a constraint may leave.
                        let by = Row::Toward(p, q, v2(0.8, 0.6), 0.0);
                        leads.push(Lead { row: rows.len(), by, from: value, to: value });
                    } else if d.way.is_some_and(|was| was != below) {
                        lead(rows.len(), Row::Toward(p, q, gap.unit(), 0.0), -value.abs());
                    }
                    way = Some(below);
                    rows.push(Row::Distance(p, q, value.abs()));
                }
                (Measure::DistanceX | Measure::DistanceY, [p, q]) => {
                    let axis = usize::from(d.measure == Measure::DistanceY);
                    let (p, q) = (need(p)? + axis, need(q)? + axis);
                    let row = meant(&[Row::Gap(p, q, value), Row::Gap(q, p, value)]);
                    lead(rows.len(), row, value);
                    rows.push(row);
                }
                (Measure::Offset, [l, p]) => {
                    let (a, b) = line(l)?;
                    let ends = match point(p) {
                        Some(p) => vec![p],
                        None => {
                            let (c, d) = line(p)?;
                            vec![c, d]
                        }
                    };
                    let sides = [value, -value];
                    let row = meant(&sides.map(|d| Row::OffLine { p: ends[0], a, b, d }));
                    lead(rows.len(), row, sides[usize::from(way == Some(1))]);
                    rows.push(row);
                    if let [_, end] = ends[..] {
                        rows.push(Row::Across([a, b, ends[0], end]));
                    }
                }
                (Measure::Radius, [c]) => rows.push(Row::Size(round(c)?.1, value)),
                (Measure::Diameter, [c]) => rows.push(Row::Size(round(c)?.1, value * 0.5)),
                (Measure::MajorRadius | Measure::MinorRadius, [c]) => {
                    let o = oval(c).ok_or_else(|| format!("'{c}' is not an ellipse of the sketch."))?;
                    let major = d.measure == Measure::MajorRadius;
                    rows.push(Row::Size(if major { Size::Long(o.v) } else { Size::Across(o.v + 2) }, value));
                }
                (Measure::Angle, [k, l]) => {
                    let ((a, b), (c, d)) = (line(k)?, line(l)?);
                    // 200 degrees is the angle of 160 seen from outside: the line stays on its side.
                    let turn = value % TAU;
                    let value = if turn.abs() > PI { turn.signum() * TAU - turn } else { turn };
                    // From whichever end of the first line, and in whichever turning sense.
                    let (ahead, back) = ([a, b, c, d], [b, a, c, d]);
                    let ways = [(ahead, value), (ahead, -value), (back, value), (back, -value)];
                    rows.push(meant(&ways.map(|(on, turn)| Row::Turn(on, turn))));
                }
                _ => return Err(format!("A {:?} dimension does not fit {:?}.", d.measure, d.on)),
            }
            settled.push(way);
        }
        s.loose = loose.len();
        rows.extend(loose);
        s.rows = rows;
        s.ways = settled;
        s.leads = leads;
        Ok(s)
    }

    /// What is measured from a line that runs the other way now is on the other side of it.
    pub fn turn_measures(&mut self, turned: impl Fn(&str) -> bool) {
        for d in &mut self.dimensions {
            let other = match d.measure {
                Measure::Offset if turned(&d.on[0]) => 1,
                Measure::Angle if turned(&d.on[0]) != turned(&d.on[1]) => 2,
                _ => continue,
            };
            d.way = d.way.map(|way| way ^ other);
        }
    }

    /// Moves the points and radii so that every constraint and dimension holds.
    pub fn solve(&mut self, values: &[f64]) -> Result<(), Unmet> {
        if self.constraints.is_empty() && self.dimensions.is_empty() {
            return Ok(());
        }
        let radius = |d: &Dimension| matches!(d.measure, Measure::MajorRadius | Measure::MinorRadius);
        if self.dimensions.iter().zip(values).any(|(d, value)| radius(d) && *value <= 0.0) {
            return Err(ModelError::model("The radii of an ellipse are above zero.").into());
        }
        let mut s = self.system(values).map_err(ModelError::model)?;
        let before = s.x.clone();
        s.settle().map_err(|why| match why {
            Unsolved::Held => Unmet::unknown(
                "Moving an ellipse or a spline to a point that is held",
                "Let go of the point, and it goes to the curve. Or draw the curve through it.",
            ),
            Unsolved::Off(worst) => Unmet::from(ModelError::model(format!(
                "The sketch cannot satisfy all its constraints and dimensions at once (off by {:.3} mm).",
                worst * 10.0
            ))),
        })?;
        self.known(&mut s, &before)?;
        for (d, way) in self.dimensions.iter_mut().zip(&s.ways) {
            d.way = *way;
        }
        let place = |id: &String| self.points.iter().position(|p| p.id == *id).unwrap_or(0) * 2;
        let turned = |id: &&String| match self.curve(id).map(|c| &c.shape) {
            Some(Shape::Line { start, end }) => s.turned(place(start), place(end)),
            _ => false,
        };
        let from_lines = self.dimensions.iter().filter(|d| matches!(d.measure, Measure::Offset | Measure::Angle));
        let turned: Vec<String> = from_lines.flat_map(|d| &d.on).filter(turned).cloned().collect();
        self.turn_measures(|id| turned.iter().any(|line| line == id));
        let mut at = 0;
        for p in &mut self.points {
            p.at = [s.x[at], s.x[at + 1]];
            at += 2;
        }
        for c in &mut self.curves {
            match &mut c.shape {
                Shape::Circle { radius, .. } => {
                    *radius = s.x[at].abs();
                    at += 1;
                }
                Shape::Ellipse { major, minor, .. } | Shape::EllipseArc { major, minor, .. } => {
                    (*major, *minor) = ([s.x[at], s.x[at + 1]], s.x[at + 2]);
                    at += 3;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Refuses to move an ellipse where it is not known how Fusion does.
    fn known(&self, s: &mut System, before: &[f64]) -> Result<(), Unmet> {
        // Fusion's own numbers hold a little less exactly than Mahito's.
        const STILL: f64 = 1e-6;
        let mut at = self.points.len() * 2;
        for c in &self.curves {
            let v = at;
            at += match c.shape {
                Shape::Circle { .. } => 1,
                Shape::Ellipse { .. } | Shape::EllipseArc { .. } => 3,
                _ => 0,
            };
            let (Shape::Ellipse { centre, .. } | Shape::EllipseArc { centre, .. }) = &c.shape else { continue };
            let o = Round { c: self.number(centre).unwrap_or(0), v };
            let still = |i: usize| (s.x[i] - before[i]).abs() < STILL;
            let same = [v, v + 1, v + 2].into_iter().all(still);
            if same && c.shape.points().iter().filter_map(|p| self.number(p)).all(|i| still(i) && still(i + 1)) {
                continue;
            }
            let (is, was) = (s.oval(o), {
                let p = |i: usize| v2(before[i], before[i + 1]);
                Oval { c: p(o.c), major: p(v), minor: before[v + 2], ..s.oval(o) }
            });
            if is.major.len() < 1e-6 || is.minor.abs() < 1e-6 {
                return Err(ModelError::model("An ellipse would shrink to nothing.").into());
            }
            let Shape::Ellipse { ends, .. } = &c.shape else {
                return Err(Unmet::unknown(
                    "Moving an elliptical arc, or changing its radii or an end of it,",
                    "Fix its centre and both of its ends, so that the other moves. Or draw it as it has to be.",
                ));
            };
            let lines = self.lines_of(&c.id);
            let end = |id: &String| ends.contains(id);
            let own = |id: &String| end(id) || id == centre || *id == c.id || lines.contains(id);
            // Along an axis, as in Fusion a dimension between its ends is.
            let along = |d: &Dimension, axis: &[String]| {
                let run = (s.p(self.number(&axis[1]).unwrap_or(0)) - s.p(self.number(&axis[0]).unwrap_or(0))).unit();
                axis.iter().all(|end| d.on.contains(end))
                    && match d.measure {
                        Measure::Distance => true,
                        Measure::DistanceX => run.y.abs() < STILL,
                        Measure::DistanceY => run.x.abs() < STILL,
                        _ => false,
                    }
            };
            let measured = |m: Measure, axis: &[String]| {
                self.dimensions.iter().any(|d| (d.measure == m && d.on.contains(&c.id)) || along(d, axis))
            };
            let changed = ((is.major.len() - was.major.len()).abs() > STILL
                && !measured(Measure::MajorRadius, &ends[..2]))
                || ((is.minor - was.minor).abs() > STILL && !measured(Measure::MinorRadius, &ends[2..]));
            let turned = is.major.unit().dist(was.major.unit()) > STILL;
            // What says how an axis runs, and what else holds the ellipse by more than its centre.
            let led = |k: &Constraint| match k.rule {
                Rule::Horizontal | Rule::Vertical | Rule::Parallel | Rule::Perpendicular => k.on.iter().any(own),
                Rule::LevelPoints | Rule::PlumbPoints => k.on.iter().all(own),
                _ => false,
            };
            let holds = |on: &[String]| on.iter().any(|id| own(id) && id != centre);
            // A point on it goes along.
            let goes = |k: &Constraint| k.rule == Rule::Concentric || (k.rule == Rule::Coincident && k.on[1] == c.id);
            let held = self.constraints.iter().any(|k| holds(&k.on) && !led(k) && !goes(k))
                || self.dimensions.iter().any(|d| holds(&d.on) && !d.on.iter().all(own) && d.measure != Measure::Angle);
            let leads = self.constraints.iter().any(led)
                || self.dimensions.iter().any(|d| d.measure == Measure::Angle && d.on.iter().any(own));
            let mirrored = self.constraints.iter().any(|k| k.rule == Rule::Symmetry && k.on.contains(&c.id));
            let drifts = s.drifts(o);
            if (changed && (!mirrored || drifts)) || (turned && !leads && (!mirrored || drifts)) || (held && drifts) {
                return Err(Unmet::unknown(
                    "Moving an ellipse by more than its centre, its radii or the direction of its axes",
                    "Fix its centre and an end of its majorAxisLine, so that the other moves. Or draw it as it has to be.",
                ));
            }
            if turned && drifts {
                return Err(Unmet::unknown(
                    "Turning an ellipse that is free to move",
                    "Fix its centre first with centerSketchPoint.isFixed = true.",
                ));
            }
        }
        Ok(())
    }

    /// The number of ways the sketch can still move.
    pub fn freedom(&self, values: &[f64]) -> Result<usize, String> {
        let mut s = self.system(values)?;
        let numbers = s.free.iter().filter(|f| **f).count();
        Ok(numbers.saturating_sub(s.rank()))
    }

    /// Whether this sketch, which is `before` with one rule more, can be drawn, and whether that
    /// rule holds something that was still loose. Fusion takes no rule that only repeats others.
    pub fn adds_to(&self, before: &Sketch, values: &[f64]) -> Result<(), Unmet> {
        let mut solved = self.clone();
        solved.solve(values)?;
        let left = solved.freedom(values).map_err(ModelError::model)?;
        let without =
            Sketch { constraints: before.constraints.clone(), dimensions: before.dimensions.clone(), ..solved };
        if without.freedom(&values[..before.dimensions.len()]).map_err(ModelError::model)? > left {
            Ok(())
        } else {
            let why = "The sketch holds that already: another rule would only repeat the ones it has.";
            Err(ModelError::model(why).into())
        }
    }

    /// What a dimension reads now.
    pub fn read(&self, measure: Measure, on: &[String]) -> Result<f64, String> {
        let probe = Sketch {
            constraints: Vec::new(),
            dimensions: vec![Dimension {
                value: Quantity::default(),
                measure,
                on: on.to_vec(),
                text: [0.0; 2],
                way: None,
            }],
            ..self.clone()
        };
        let s = probe.system(&[0.0])?;
        Ok(match s.rows.get(s.shaped).ok_or("Nothing to measure.")? {
            Row::Size(size, _) if measure == Measure::Diameter => 2.0 * s.size(*size),
            row => s.residual(row).abs(),
        })
    }

    /// The angle between two lines, in the one of the four quadrants they make that holds `text`.
    pub fn angle_at(&self, on: &[String], text: V2) -> Result<f64, String> {
        let line = |id: &String| match self.curve(id).map(|c| self.geometry(c)) {
            Some(Drawn::Plain(Curve::Line { a, b })) => Ok((a, (b - a).unit())),
            _ => Err("An angle is between two lines.".to_owned()),
        };
        let [one, two] = on else { return Err("An angle is between two lines.".into()) };
        let ((a, u), (b, v)) = (line(one)?, line(two)?);
        let across = u.cross(v);
        if across.abs() < 1e-9 {
            return Err("The lines are parallel.".into());
        }
        let meet = a + u * ((b - a).cross(v) / across);
        let to = text - meet;
        // How far along each line the text is, on its own side of where they meet.
        let (p, q) = (to.cross(v) / across, u.cross(to) / across);
        let angle = (u * p.signum()).dot(v * q.signum()).clamp(-1.0, 1.0).acos();
        Ok(angle)
    }

    /// Makes two points one: whatever used the second uses the first.
    pub fn merge(&mut self, keep: &str, gone: &str) {
        let swap = |id: &mut String| {
            if id == gone {
                *id = keep.to_owned();
            }
        };
        self.curves.iter_mut().flat_map(|c| c.shape.points_mut()).for_each(swap);
        self.constraints.iter_mut().flat_map(|c| &mut c.on).for_each(swap);
        self.dimensions.iter_mut().flat_map(|d| &mut d.on).for_each(swap);
        self.constraints.retain(|c| !(c.rule == Rule::Coincident && c.on[0] == c.on[1]));
        self.points.retain(|p| p.id != gone);
    }
}

// --- profiles ----------------------------------------------------------------------------------

/// Whether two boxes, each by its lowest and its highest corner, have nothing in common.
fn apart(a: [V2; 2], b: [V2; 2]) -> bool {
    let past = |p: [V2; 2], q: [V2; 2]| p[1].x < q[0].x || p[1].y < q[0].y;
    past(a, b) || past(b, a)
}

/// A closed region of a sketch: its boundary, and the curves that make it up.
#[derive(Clone, Debug)]
pub struct Found {
    /// With an ellipse or a spline round it all of it is short straight lines here: see `round`.
    pub profile: Profile,
    /// Its loops as they are, the outer one first, if there is an ellipse or a spline round it; empty
    /// if there is none.
    pub round: Vec<Loop>,
    /// The ids of the curves round it, sorted.
    pub curves: Vec<String>,
    /// The curves of each loop round it in their order, and whether it is on the left of them.
    loops: Vec<Vec<(String, bool)>>,
    sides: Vec<Side>,
    /// The corners of a box round it.
    bounds: [V2; 2],
    /// A point inside.
    pub inside: V2,
}

/// What a reference means, and whether that is as it was. That is not said of what only is beside its line.
pub type Meant = (Vec<Found>, Option<bool>);

/// Where a region lies along a stretch of a curve, from one crossing to the next.
#[derive(Clone, Debug)]
struct Side {
    /// The same for every region found at the same time.
    stretch: usize,
    curve: String,
    left: bool,
}

impl Found {
    /// How to refer to it, in the sketch it is in, as a profile that was picked.
    pub fn refer(&self, sketch: &str) -> ProfileRef {
        ProfileRef {
            sketch: sketch.to_owned(),
            curves: self.curves.clone(),
            loops: Vec::new(),
            at: [self.inside.x, self.inside.y],
            hung: None,
        }
    }

    /// Curves that follow on each other and do not close, which only a wall can go along.
    pub(crate) fn along(curves: Loop<Curve>) -> Found {
        let mut names: Vec<String> =
            curves.iter().map(|(_, id)| id.rsplit('.').next().unwrap_or_default().to_owned()).collect();
        names.sort();
        let inside = curves[0].0.at(0.5);
        Found {
            profile: Profile::of(vec![curves]),
            round: Vec::new(),
            curves: names,
            loops: Vec::new(),
            sides: Vec::new(),
            bounds: [inside; 2],
            inside,
        }
    }

    /// Whether another region of the same sketch is a piece of this one, or all of it.
    pub fn covers(&self, other: &Found) -> bool {
        self.inside.dist(other.inside) < 1e-9 || profile_contains(&self.profile, other.inside)
    }

    /// The same for a part of what a feature is made from.
    fn refer_exactly(&self, sketch: &str) -> ProfileRef {
        let name = |(curve, left): &(String, bool)| if *left { curve.clone() } else { format!("-{curve}") };
        ProfileRef { loops: self.loops.iter().map(|l| l.iter().map(name).collect()).collect(), ..self.refer(sketch) }
    }

    /// Brings a reference up to date with this, which it was found to mean. `whole` says that it has all
    /// of the same boundary.
    pub fn renew(&self, r: &mut ProfileRef, whole: bool) {
        if whole || !self.has(v2(r.at[0], r.at[1])) {
            r.at = [self.inside.x, self.inside.y];
        }
        if whole {
            let now = self.refer_exactly(&r.sketch);
            let (is, was) = (stays_of(&now), stays_of(r));
            if !was.iter().all(|stay| is.contains(stay)) {
                r.loops = now.loops;
            }
        }
    }

    /// How far it is from a point; less than nothing if the point is in it.
    fn miss(&self, at: V2) -> f64 {
        if self.has(at) { -1.0 } else { self.inside.dist(at) }
    }

    pub fn has(&self, at: V2) -> bool {
        profile_contains(&self.profile, at)
    }

    /// The profile with its curves as they are, to make a solid of.
    pub fn exact(self) -> Result<Profile, ModelError> {
        if !self.is_free() {
            return Ok(self.profile);
        }
        let joined = |l: &Loop| (0..l.len()).all(|i| l[i].0.end().dist(l[(i + 1) % l.len()].0.start()) < 2.0 * JOIN);
        if self.round.iter().all(joined) { Ok(Profile::new(self.round)) } else { Err(untold()) }
    }

    /// Whether there is an ellipse or a spline round it.
    pub fn is_free(&self) -> bool {
        !self.round.is_empty()
    }

    pub fn area(&self) -> f64 {
        if self.is_free() { self.moments().0 } else { self.profile.area() }
    }

    fn moments(&self) -> (f64, V2) {
        // Curves that lie on each other but for a little don't end where the next begins.
        let steps = |l: &[(Stretch, Label)]| -> Vec<(f64, V2)> {
            let next = l.iter().cycle().skip(1);
            let gaps = l.iter().zip(next).map(|((s, _), (n, _))| (s.at(s.to), n.at(n.from)));
            let gaps = gaps.map(|(p, q)| (p.cross(q) * 0.5, (p + q) * (p.cross(q) / 6.0)));
            l.iter().map(|(s, _)| s.moments()).chain(gaps).collect()
        };
        let all = self.round.iter().flat_map(|l| steps(l));
        all.fold((0.0, v2(0.0, 0.0)), |(area, sum), (a, s)| (area + a, sum + s))
    }

    /// The centroid of a profile, from Green's theorem over its curves.
    pub fn centroid(&self) -> V2 {
        if self.is_free() {
            let (area, sum) = self.moments();
            return sum * (1.0 / area);
        }
        const NODES: [(f64, f64); 5] = [
            (0.046_910_077_030_668, 0.118_463_442_528_094_5),
            (0.230_765_344_947_158_5, 0.239_314_335_249_683_2),
            (0.5, 0.284_444_444_444_444_4),
            (0.769_234_655_052_841_5, 0.239_314_335_249_683_2),
            (0.953_089_922_969_332, 0.118_463_442_528_094_5),
        ];
        let (mut area, mut sum) = (0.0, v2(0.0, 0.0));
        for curve in self.profile.curves().filter_map(|(c, _)| c.plain()) {
            const PARTS: usize = 8;
            for part in 0..PARTS {
                for (x, w) in NODES {
                    let t = (part as f64 + x) / PARTS as f64;
                    let p = curve.at(t);
                    let d = match curve {
                        Curve::Line { a, b } => b - a,
                        Curve::Arc { c, sweep, .. } => (p - c).left() * sweep,
                    };
                    let k = p.cross(d) * w / PARTS as f64;
                    area += k * 0.5;
                    sum = sum + p * (k / 3.0);
                }
            }
        }
        sum * (1.0 / area)
    }
}

/// A piece of the boundary of a region: a curve, whether the region is on its left, and the curves it
/// meets at its ends, sorted.
type Stay<'a> = (&'a str, bool, [&'a str; 2]);

/// The pieces of loops of curves. Two regions with one in common are the same one, moved.
fn stays<'a>(loops: impl IntoIterator<Item = Vec<(&'a str, bool)>>) -> Vec<Stay<'a>> {
    let mut out = Vec::new();
    for l in loops {
        let n = l.len();
        for (i, &(curve, left)) in l.iter().enumerate() {
            let mut ends = [l[(i + n - 1) % n].0, l[(i + 1) % n].0];
            ends.sort_unstable();
            out.push((curve, left, ends));
        }
    }
    out
}

fn stays_of(r: &ProfileRef) -> Vec<Stay<'_>> {
    fn side(name: &str) -> (&str, bool) {
        name.strip_prefix('-').map_or((name, true), |curve| (curve, false))
    }
    stays(r.loops.iter().map(|l| l.iter().map(|name| side(name)).collect()))
}

/// Regions that touch.
struct Outline {
    regions: Vec<Found>,
    /// The stretches of curves that are round them all, so without those between two of them, each with
    /// its curve.
    outer: BTreeMap<usize, String>,
}

impl Outline {
    /// The outlines of regions that were found at the same time.
    fn round(found: Vec<Found>) -> Vec<Outline> {
        let groups = grouped(&found, |a, b| a.sides.iter().any(|s| b.sides.iter().any(|t| s.stretch == t.stretch)));
        let mut found: Vec<Option<Found>> = found.into_iter().map(Some).collect();
        let of = |group: Vec<usize>| {
            let regions: Vec<Found> = group.into_iter().filter_map(|i| found[i].take()).collect();
            // Whether there is something on the left and on the right.
            let mut stretches: BTreeMap<usize, (&str, [bool; 2])> = BTreeMap::new();
            for side in regions.iter().flat_map(|f| &f.sides) {
                stretches.entry(side.stretch).or_insert((&side.curve, [false; 2])).1[usize::from(side.left)] = true;
            }
            stretches.retain(|_, (_, [left, right])| left != right);
            let outer = stretches.into_iter().map(|(stretch, (curve, _))| (stretch, curve.to_owned())).collect();
            Outline { regions, outer }
        };
        groups.into_iter().map(of).collect()
    }
}

/// The numbers of things, together with those they are joined to, also by way of others.
fn grouped<T>(things: &[T], joined: impl Fn(&T, &T) -> bool) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, thing) in things.iter().enumerate() {
        let mut with = groups.extract_if(.., |g| g.iter().any(|&k| joined(&things[k], thing)));
        let mut all = with.next().unwrap_or_default();
        all.extend(with.flatten());
        all.push(i);
        groups.push(all);
    }
    groups.iter_mut().for_each(|g| g.sort_unstable());
    groups.sort();
    groups
}

/// The parameters where two curves meet, on each.
fn crossings(a: &Curve, b: &Curve) -> Vec<(f64, f64)> {
    let on_arc = |p: V2, curve: &Curve| -> Option<f64> {
        let Curve::Arc { c, r, start, sweep } = *curve else { return None };
        let slack = 1e-7 / r;
        let turn = ((p - c).angle() - start).rem_euclid(TAU);
        let turn = if turn > TAU - slack { 0.0 } else { turn };
        (turn <= sweep + slack).then(|| (turn / sweep).min(1.0))
    };
    let on_line = |p: V2, curve: &Curve| -> Option<f64> {
        let Curve::Line { a, b } = *curve else { return None };
        let d = b - a;
        let t = (p - a).dot(d) / d.dot(d);
        let slack = 1e-7 / d.len();
        (t >= -slack && t <= 1.0 + slack).then(|| t.clamp(0.0, 1.0))
    };
    let find = |p: V2, c: &Curve| if matches!(c, Curve::Line { .. }) { on_line(p, c) } else { on_arc(p, c) };
    let mut spots: Vec<V2> = Vec::new();
    match (*a, *b) {
        (Curve::Line { a: p, b: q }, Curve::Line { a: r, b: s }) => {
            let (d, e) = (q - p, s - r);
            let det = d.cross(e);
            if det.abs() > 1e-12 * d.len() * e.len() {
                spots.push(p + d * ((r - p).cross(e) / det));
            } else if d.unit().cross(r - p).abs() < 1e-7 {
                spots.extend([p, q, r, s]);
            }
        }
        (Curve::Line { a: p, b: q }, Curve::Arc { c, r, .. })
        | (Curve::Arc { c, r, .. }, Curve::Line { a: p, b: q }) => {
            let d = (q - p).unit();
            let foot = p + d * (c - p).dot(d);
            let h = foot.dist(c);
            if h < r + 1e-7 {
                let half = (r * r - h * h).max(0.0).sqrt();
                // Touching is one point, however the rounding fell.
                spots.extend(if half < 1e-4 * r.min(1.0) {
                    vec![foot]
                } else {
                    vec![foot + d * half, foot - d * half]
                });
            }
        }
        (Curve::Arc { c, r, .. }, Curve::Arc { c: e, r: s, .. }) => {
            let gap = c.dist(e);
            if gap < 1e-9 {
                if (r - s).abs() < 1e-7 {
                    spots.extend([a.at(0.0), a.at(1.0), b.at(0.0), b.at(1.0)]);
                }
            } else if gap < r + s + 1e-7 && gap > (r - s).abs() - 1e-7 {
                let d = (e - c) * (1.0 / gap);
                let along = (gap * gap + r * r - s * s) / (2.0 * gap);
                let half = (r * r - along * along).max(0.0).sqrt();
                let foot = c + d * along;
                spots.extend(if half < 1e-4 * r.min(1.0) {
                    vec![foot]
                } else {
                    vec![foot + d.left() * half, foot - d.left() * half]
                });
            }
        }
    }
    spots.into_iter().filter_map(|p| Some((find(p, a)?, find(p, b)?))).collect()
}

fn part(curve: &Curve, from: f64, to: f64) -> Curve {
    match *curve {
        Curve::Line { .. } => Curve::Line { a: curve.at(from), b: curve.at(to) },
        Curve::Arc { c, r, start, sweep } => {
            Curve::Arc { c, r, start: start + sweep * from, sweep: sweep * (to - from) }
        }
    }
}

/// What is not made then, as nobody has looked what becomes of it in Fusion.
pub(crate) const REGROUPED: &str =
    "What goes by the outline of a face with a side that has come apart or together since";

impl Sketch {
    /// Every region the sketch's curves enclose. `label` names the side face a curve sweeps.
    pub fn profiles(&self, label: impl Fn(&str) -> String) -> Result<Vec<Found>, ModelError> {
        self.regions(|_| true, label)
    }

    /// The regions that each of a feature's references means; none for one that is lost, which the feature goes on
    /// without.
    ///
    /// Those that share curves are looked for among the regions that their curves make, and other curves
    /// count for nothing. As in Fusion, one is found by any piece of its boundary that is still there.
    pub fn meant(&self, refs: &[&ProfileRef], label: impl Fn(&str) -> String) -> Result<Vec<Meant>, ModelError> {
        let mut out: Vec<Meant> = vec![(Vec::new(), Some(false)); refs.len()];
        let at = |r: &ProfileRef| v2(r.at[0], r.at[1]);
        if refs.iter().any(|r| r.loops.is_empty()) {
            let all = self.profiles(&label)?;
            for (r, out) in refs.iter().zip(&mut out) {
                out.0.extend(pick(&all, &r.curves, at(r)).cloned());
            }
            return Ok(out);
        }
        for group in grouped(refs, |a, b| a.curves.iter().any(|c| b.curves.contains(c))) {
            let among = |id: &str| group.iter().any(|&i| refs[i].curves.iter().any(|c| c == id));
            let found = self.regions(among, &label)?;
            // A dimension below zero turns lines and arcs round, and then a region is on their other side.
            for turned in [false, true] {
                self.follow(refs, &group, &found, turned, &mut out);
                if group.iter().any(|&i| !out[i].0.is_empty()) {
                    break;
                }
            }
            if group.iter().any(|&i| !out[i].0.is_empty()) {
                continue;
            }
            // With nothing left of any, each is what its own curves bound on the sides it was on.
            for i in group {
                let r = refs[i];
                let mut own = self.regions(|id| r.curves.iter().any(|c| c == id), &label)?;
                let sides = stays_of(r);
                own.retain(|f| {
                    f.sides.iter().all(|s| sides.iter().any(|&(c, left, _)| c == s.curve && left == s.left))
                });
                out[i].0 = own;
            }
        }
        for (r, out) in refs.iter().zip(&mut out).filter(|(_, out)| out.0.is_empty()) {
            *out = (self.beside_outline(r, &label)?.into_iter().collect(), None);
        }
        // The last resort is the remembered point.
        if out.iter().all(|(found, _)| found.is_empty()) {
            let all = self.profiles(&label)?;
            for (r, out) in refs.iter().zip(&mut out) {
                out.0.extend(all.iter().find(|f| f.has(at(r))).cloned());
            }
        }
        Ok(out)
    }

    /// Whether a curve or a point is of an outline with a side of which curves have come apart or together.
    pub fn is_unsure(&self, id: &str) -> bool {
        let of = |c: &Entity| c.id == id || c.shape.points().iter().any(|p| *p == id);
        self.regrouped && self.curves.iter().any(|c| c.face.is_some() && of(c))
    }

    /// Whether something in the sketch goes by such a curve or point.
    pub fn leans_on_unsure(&self) -> bool {
        let drawn = self.curves.iter().filter(|c| c.face.is_none()).flat_map(|c| c.shape.points());
        let measured = self.constraints.iter().map(|c| &c.on).chain(self.dimensions.iter().map(|d| &d.on));
        self.regrouped && drawn.chain(measured.flatten()).any(|id| self.is_unsure(id))
    }

    /// Whether what was found for a reference can be told to be what Fusion goes on with, or else what cannot.
    pub fn still_means(&self, r: &mut ProfileRef, found: &[Found]) -> Result<(), &'static str> {
        let of = |id: &String| self.curve(id);
        let kept = |id: &String| found.iter().all(|f| f.curves.contains(id));
        if r.curves.iter().any(|id| of(id).is_some_and(|c| c.stands_in) && !kept(id)) {
            return Err("A profile along the outline of a face that has come apart like this");
        }
        if r.curves.iter().any(|id| self.is_unsure(id)) {
            return Err(REGROUPED);
        }
        let outline: Vec<&Entity> = self.curves.iter().filter(|c| c.face.is_some()).collect();
        let ends = |c: &Entity| c.shape.ends().map(|ends| ends.map(String::clone));
        let corners: Vec<String> = outline.iter().filter_map(|c| ends(c)).flatten().collect();
        let hangs = |c: &Entity| c.face.is_none() && ends(c).iter().flatten().any(|p| corners.contains(p));
        let own = || r.curves.iter().filter_map(of);
        if !own().any(|c| c.face.is_some()) || !own().any(hangs) {
            return Ok(());
        }
        let area: f64 = found.iter().map(Found::area).sum();
        let Some((_, was)) = r.hung.filter(|(turned, _)| *turned != self.turned) else {
            r.hung = Some((self.turned, area));
            return Ok(());
        };
        // When the sketch itself turns over, Fusion has what was drawn from the start of the second line elsewhere, and
        // with that other regions. One without it that is as large as it was is the same there.
        let name = |c: &Entity| c.face.as_ref().map(|face| face.face.clone());
        let second =
            |c: &Entity| outline.iter().filter(|other| name(other) == name(c)).nth(1).is_some_and(|s| s.id == c.id);
        let moved: Vec<String> =
            outline.iter().filter(|c| second(c)).filter_map(|c| Some(ends(c)?[0].clone())).collect();
        let round = || found.iter().flat_map(|f| &f.curves).filter_map(of);
        let elsewhere = round().any(|c| c.face.is_none() && ends(c).iter().flatten().any(|p| moved.contains(p)));
        let same = !elsewhere && (area - was).abs() < 1e-6 * was.max(1.0);
        same.then_some(()).ok_or("A profile between lines from the corners of an outline that has turned over")
    }

    /// What became of a region along a line that came with a face, when that turned round and met other lines at its
    /// ends. The region stays along the line, and is closed by a curve that is drawn from one of those ends now.
    fn beside_outline(&self, r: &ProfileRef, label: impl Fn(&str) -> String) -> Result<Option<Found>, ModelError> {
        let own = r.curves.iter().filter_map(|id| self.curve(id));
        let sides: Vec<&Entity> = own.filter(|c| c.face.is_some()).collect();
        let ends: Vec<&String> = sides.iter().filter_map(|c| c.shape.ends()).flatten().collect();
        let mut found = Vec::new();
        for other in self.curves.iter().filter(|c| !r.curves.contains(&c.id)) {
            if other.shape.ends().is_some_and(|own| own.iter().any(|p| ends.contains(p))) {
                found.extend(self.regions(|id| id == other.id || r.curves.iter().any(|c| c == id), &label)?);
            }
        }
        found.retain(|f| sides.iter().any(|c| f.curves.contains(&c.id)));
        let lost = |f: &Found| r.curves.iter().filter(|id| !f.curves.contains(id)).count();
        let miss = |f: &Found| (lost(f), f.miss(v2(r.at[0], r.at[1])));
        Ok(found
            .into_iter()
            .map(|f| (miss(&f), f))
            .min_by(|(p, _), (q, _)| p.0.cmp(&q.0).then(p.1.total_cmp(&q.1)))
            .map(|(_, f)| f))
    }

    /// Finds the references of a group by the pieces of their boundaries.
    fn follow(&self, refs: &[&ProfileRef], group: &[usize], found: &[Found], turned: bool, out: &mut [Meant]) {
        let circle = |id: &str| self.curve(id).is_some_and(|c| matches!(c.shape, Shape::Circle { .. }));
        let forget = |all: &mut Vec<Stay>| {
            if turned {
                all.iter_mut().filter(|(curve, ..)| !circle(curve)).for_each(|(_, left, _)| *left = true);
            }
        };
        let there: Vec<_> = found
            .iter()
            .map(|f| (f, stays(f.loops.iter().map(|l| l.iter().map(|(c, left)| (c.as_str(), *left)).collect()))))
            .map(|(f, mut all)| {
                forget(&mut all);
                (f, all)
            })
            .collect();
        // Several can have the same boundary, as the ends of a bar across a circle. Each of those takes
        // the nearest that no other has, while there are any.
        let mut taken: Vec<(&Vec<Vec<String>>, usize)> = Vec::new();
        let faced = |id: &String| self.curve(id).is_some_and(|c| c.face.is_some());
        let outlined = group.iter().any(|&i| refs[i].curves.iter().any(faced));
        for &i in group {
            let (r, mut own) = (refs[i], stays_of(refs[i]));
            forget(&mut own);
            // What the outer loop has in common with that of the other counts for more than all of the rest. A line
            // of an outline round a hole can turn round, and then the hole has the line where this had it.
            let outer = if outlined { r.loops.first().map_or(0, Vec::len) } else { 0 };
            let outer_of = |f: &Found| f.loops.first().map_or(0, Vec::len);
            let same = |all: &Vec<Stay>, first: usize| {
                let held = |stays: &[Stay], all: &[Stay]| stays.iter().filter(|stay| all.contains(stay)).count();
                (held(&own[..outer], &all[..first]) > 0, held(&own, all))
            };
            let most = there.iter().map(|(f, all)| same(all, outer_of(f))).max().unwrap_or_default();
            if most.1 == 0 {
                continue;
            }
            let far = |k: usize| (taken.contains(&(&r.loops, k)), there[k].0.miss(v2(r.at[0], r.at[1])));
            let best = (0..there.len())
                .filter(|&k| same(&there[k].1, outer_of(there[k].0)) == most)
                .min_by(|&p, &q| far(p).0.cmp(&far(q).0).then(far(p).1.total_cmp(&far(q).1)));
            if let Some(k) = best {
                taken.push((&r.loops, k));
                out[i] = (vec![there[k].0.clone()], Some(most.1 == own.len()));
            }
        }
    }

    /// References to picked regions, all found at the same time, that mean exactly those: the curves that
    /// have them on one side only somewhere part the sketch into regions that are picked or not, and each
    /// that is gets its own.
    pub fn refer(&self, sketch: &str, mut picked: Vec<Found>) -> Result<Vec<ProfileRef>, ModelError> {
        let mut seen: Vec<V2> = Vec::new();
        picked.retain(|p| {
            let new = !seen.contains(&p.inside);
            seen.push(p.inside);
            new
        });
        let outlines = Outline::round(picked.clone());
        let round: Vec<&String> = outlines.iter().flat_map(|o| o.outer.values()).collect();
        if !picked.iter().flat_map(|p| &p.curves).all(|c| round.contains(&c)) {
            let mut cells = self.regions(|id| round.iter().any(|c| *c == id), str::to_owned)?;
            picked = picked.iter().flat_map(|p| cells.extract_if(.., |c| c.covers(p)).collect::<Vec<_>>()).collect();
        }
        Ok(picked.iter().map(|cell| cell.refer_exactly(sketch)).collect())
    }

    /// Makes one region of those that touch or overlap, without the curves between them.
    pub fn together(&self, found: &[Found], label: impl Fn(&str) -> String) -> Result<Vec<Found>, ModelError> {
        let near = |a: &Found, b: &Found| !apart(a.bounds, b.bounds);
        let one = |group: Vec<usize>| -> Result<Vec<Found>, ModelError> {
            let found: Vec<&Found> = group.iter().map(|&i| &found[i]).collect();
            if let [alone] = found[..] {
                return Ok(vec![alone.clone()]);
            }
            let among = |id: &str| found.iter().any(|f| f.curves.iter().any(|c| c == id));
            let mut all = self.regions(among, &label)?;
            let pieces = found.iter().flat_map(|f| all.extract_if(.., |p| f.covers(p)).collect::<Vec<_>>()).collect();
            let one = |o: Outline| -> Result<Vec<Found>, ModelError> {
                if o.regions.len() == 1 {
                    return Ok(o.regions);
                }
                let mut whole = self.regions_within(among, |stretch| o.outer.contains_key(&stretch), &label)?;
                whole.retain(|w| o.regions.iter().any(|piece| w.covers(piece)));
                Ok(whole)
            };
            Ok(Outline::round(pieces).into_iter().map(one).collect::<Result<Vec<_>, _>>()?.concat())
        };
        Ok(grouped(found, near).into_iter().map(one).collect::<Result<Vec<_>, _>>()?.concat())
    }

    /// The regions that some of the curves enclose.
    fn regions(&self, among: impl Fn(&str) -> bool, label: impl Fn(&str) -> String) -> Result<Vec<Found>, ModelError> {
        self.regions_within(among, |_| true, label)
    }

    /// The same, of only some of the stretches that those curves cut each other into.
    fn regions_within(
        &self,
        among: impl Fn(&str) -> bool,
        within: impl Fn(usize) -> bool,
        label: impl Fn(&str) -> String,
    ) -> Result<Vec<Found>, ModelError> {
        let mut curves: Vec<(&Entity, Drawn)> = self
            .curves
            .iter()
            .filter(|c| !c.construction && among(&c.id))
            .map(|c| (c, self.geometry(c)))
            .filter(|(_, g)| !g.is_empty())
            .collect();
        let bent = curves.iter().any(|(c, _)| c.shape.is_free());
        let mut rooms: Vec<[V2; 2]> = Vec::new();
        if bent {
            // Of those that are the same the first counts.
            let mut k = 0;
            while k < curves.len() {
                let (one, drawn) = &curves[k];
                let either = |other: &Entity| one.shape.is_free() || other.shape.is_free();
                let room = drawn.room();
                let mut before =
                    curves[..k].iter().zip(&rooms).filter(|((other, _), r)| either(other) && !apart(**r, room));
                if before.any(|((_, before), _)| alike(before, drawn)) {
                    curves.remove(k);
                } else {
                    rooms.push(room);
                    k += 1;
                }
            }
        }
        // Cut the curves where they meet.
        let mut stops: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; curves.len()];
        let mut met: Vec<[(usize, f64); 2]> = Vec::new();
        let mut parts: Vec<(usize, usize, Part)> = Vec::new();
        for i in 0..curves.len() {
            if curves[i].0.shape.is_free() {
                stops[i].extend(knots(&curves[i].1).into_iter().flat_map(|(t, u)| [t, u]));
            }
            for j in i + 1..curves.len() {
                let found = match (&curves[i].1, &curves[j].1) {
                    (Drawn::Plain(a), Drawn::Plain(b)) => crossings(a, b),
                    _ if apart(rooms[i], rooms[j]) => continue,
                    (a, b) => {
                        let found = meets(a, b);
                        parts.extend(shared(a, b, &found).into_iter().map(|part| (j, i, part)));
                        found
                    }
                };
                for (t, u) in found {
                    if bent {
                        met.push([(i, t), (j, u)]);
                    } else {
                        stops[i].push(t);
                        stops[j].push(u);
                    }
                }
            }
        }
        let slack: Vec<f64> = curves.iter().map(|(_, curve)| JOIN / curve.len()).collect();
        // At an end of a curve, though rounding may put it beside that.
        let tip = |(k, t): (usize, f64)| t < slack[k] || t > 1.0 - slack[k];
        // Of what lies on each other the first counts, and the others are gone there. Where that begins and
        // ends they are joined, the one that stays first.
        let mut gone: Vec<Vec<Gone>> = curves.iter().map(|_| Vec::new()).collect();
        let mut joins: Vec<[(usize, f64); 2]> = Vec::new();
        parts.sort_by_key(|(j, i, _)| (*j, *i));
        for (j, i, part) in parts {
            for [(t, from), (s, to)] in left(part, &gone[i], |t| curves[j].1.nearest(curves[i].1.at(t))) {
                joins.extend([[(i, t), (j, from)], [(i, s), (j, to)]]);
                gone[j].push(Gone { from: from.min(to), to: from.max(to), by: i });
            }
        }
        let lost = |(k, t): (usize, f64)| gone[k].iter().find(|g| t > g.from + slack[k] && t < g.to - slack[k]);
        let point = |(k, t): (usize, f64)| curves[k].1.at(t);
        let mut places: Vec<[(usize, f64); 2]> = Vec::new();
        for place in &met {
            let (one, two) = match place.map(lost) {
                [None, None] => {
                    places.push(*place);
                    continue;
                }
                [Some(gone), None] => (gone.by, place[1]),
                [None, Some(gone)] => (gone.by, place[0]),
                [Some(_), Some(_)] => continue,
            };
            // What ends on a part that is gone ends on what is there instead.
            let known = |other: &[(usize, f64); 2]| {
                other.iter().any(|on| on.0 == one)
                    && other.iter().any(|on| on.0 == two.0 && point(*on).dist(point(two)) < ALIKE)
            };
            if one != two.0 && tip(two) && !met.iter().any(known) {
                joins.push([(one, curves[one].1.nearest(point(two))), two]);
            }
        }
        // Where three touch is one place, though each two of them have it somewhere else: the more alike
        // they bend, the less there is to tell it by.
        let end = |place: &[(usize, f64); 2]| place.iter().any(|on| tip(*on));
        places.sort_by_key(|place| !end(place));
        places.splice(0..0, joins.iter().copied());
        for k in 0..places.len() {
            let one = |(a, t): (usize, f64), before: &[(usize, f64); 2]| {
                let (_, s) = *before.iter().find(|(b, _)| *b == a)?;
                let curve = &curves[a].1;
                let there = curve.at(s);
                let near = there.dist(curve.at(t)) < 0.1 && (s - t).abs() < 0.1;
                let all = || before.iter().chain(&places[k]).all(|(b, _)| curve.stays(s, t, &curves[*b].1));
                (near && all()).then_some(there)
            };
            let known = places[..k].iter().find_map(|before| places[k].iter().find_map(|on| one(*on, before)));
            if let (Some(there), false) = (known, k < joins.len() || end(&places[k])) {
                places[k] = places[k].map(|(a, _)| (a, curves[a].1.nearest(there)));
            }
            places[k].iter().for_each(|(a, t)| stops[*a].push(*t));
        }
        let mut points: Vec<V2> = Vec::new();
        let mut weld = |p: V2| -> u32 {
            let p = joins.iter().rev().fold(p, |p, [on, by]| if point(*by).dist(p) < JOIN { point(*on) } else { p });
            match points.iter().position(|q| q.dist(p) < JOIN) {
                Some(i) => i as u32,
                None => {
                    points.push(p);
                    points.len() as u32 - 1
                }
            }
        };
        for (stops, &slack) in stops.iter_mut().zip(&slack) {
            stops.sort_by(f64::total_cmp);
            stops.dedup_by(|b, a| *b - *a < slack);
            if let Some(last) = stops.last_mut()
                && 1.0 - *last < slack
            {
                *last = 1.0;
            }
        }
        // Each piece as short straight segments, so the regions can be found among polygons.
        struct Piece {
            source: usize,
            stretch: Stretch,
            /// Where it is cut, if the sketch has ellipses or splines.
            cuts: Vec<f64>,
        }
        impl Piece {
            fn curve(&self) -> Option<Curve> {
                self.stretch.curve.plain().map(|c| part(&c, self.stretch.from, self.stretch.to))
            }
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for (source, ((_, curve), stops)) in curves.iter().zip(&stops).enumerate() {
            let mut spans: Vec<[f64; 2]> = stops.windows(2).map(|w| [w[0], w[1]]).collect();
            // Where a closed one begins is no end, unless another is there.
            let there = |place: &[(usize, f64); 2]| place.iter().any(|on| on.0 == source && tip(*on));
            if bent && spans.len() > 1 && curve.at(0.0).dist(curve.at(1.0)) < JOIN && !places.iter().any(there) {
                let first = spans.remove(0);
                if let Some(last) = spans.last_mut() {
                    last[1] = 1.0 + first[1];
                }
            }
            spans.retain(|[from, to]| lost((source, (0.5 * (from + to)) % 1.0)).is_none());
            pieces.extend(spans.into_iter().map(|[from, to]| {
                let stretch = Stretch { curve: curve.clone(), from, to };
                Piece { source, stretch, cuts: Vec::new() }
            }));
        }
        let mut segments: Vec<(u32, u32)> = Vec::new();
        let mut owner: Vec<(usize, bool)> = Vec::new();
        if bent {
            // A closed one that meets nothing has a point of its own, however close another is.
            let alone = |p: &Piece| {
                p.stretch.to - p.stretch.from == 1.0
                    && curves[p.source].0.shape.is_free()
                    && !places.iter().flatten().any(|(k, _)| *k == p.source)
                    && p.stretch.at(0.0).dist(p.stretch.at(1.0)) < JOIN
            };
            let mut ends: Vec<[u32; 2]> = pieces
                .iter()
                .map(|p| if alone(p) { [0; 2] } else { [p.stretch.from, p.stretch.to].map(|t| weld(p.stretch.at(t))) })
                .collect();
            for (p, ends) in pieces.iter().zip(&mut ends).filter(|(p, _)| alone(p)) {
                *ends = [points.len() as u32; 2];
                points.push(p.stretch.at(0.0));
            }
            // Of those that lie on each other the first counts.
            let mut own: Vec<usize> = Vec::new();
            for (i, p) in pieces.iter().enumerate() {
                let same = |k: usize| ends[k] == ends[i] || (ends[k][0] == ends[i][1] && ends[k][1] == ends[i][0]);
                let short = ends[i][0] == ends[i][1] && p.stretch.to - p.stretch.from < 1.0 && {
                    let half = p.stretch.at(0.5 * (p.stretch.from + p.stretch.to));
                    half.dist(p.stretch.at(p.stretch.from)) < JOIN
                };
                if !short && !own.iter().any(|&k| same(k) && pieces[k].stretch.is(&p.stretch)) {
                    own.push(i);
                }
            }
            own.retain(|i| within(*i));
            let stretches: Vec<Stretch> = own.iter().map(|&i| pieces[i].stretch.clone()).collect();
            for (&i, cuts) in own.iter().zip(cuts(&stretches).ok_or_else(untold)?) {
                let mut last = ends[i][0];
                for (k, t) in cuts.iter().enumerate().skip(1) {
                    let next = if k + 1 == cuts.len() {
                        ends[i][1]
                    } else {
                        points.push(pieces[i].stretch.at(*t));
                        points.len() as u32 - 1
                    };
                    segments.push((last.min(next), last.max(next)));
                    owner.push((i, last < next));
                    last = next;
                }
                pieces[i].cuts = cuts;
            }
        } else {
            for (i, piece) in pieces.iter().enumerate() {
                let Some(curve) = piece.curve() else { continue };
                let n = match curve {
                    Curve::Line { .. } => 1,
                    Curve::Arc { sweep, .. } => ((sweep.abs() / (PI / 60.0)).ceil() as usize).max(3),
                };
                let ids: Vec<u32> = (0..=n).map(|i| weld(curve.at(i as f64 / n as f64))).collect();
                for w in ids.windows(2) {
                    let key = (w[0].min(w[1]), w[0].max(w[1]));
                    // Two curves on top of each other count once.
                    if w[0] != w[1] && within(i) && !segments.contains(&key) {
                        segments.push(key);
                        owner.push((i, w[0] < w[1]));
                    }
                }
            }
        }
        let mut regions = arrange::regions(&points, &segments);
        // A line from a hole to the edge has the same region on both sides, and bounds nothing.
        let mut between: Vec<(u32, u32)> = Vec::new();
        for region in &regions {
            let steps = region.loops().flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])));
            let mut keys: Vec<(u32, u32)> = steps.map(|(a, b)| (a.min(b), a.max(b))).collect();
            keys.sort_unstable();
            between.extend(keys.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0]));
        }
        if !between.is_empty() {
            (segments, owner) = segments.into_iter().zip(owner).filter(|(s, _)| !between.contains(s)).unzip();
            regions = arrange::regions(&points, &segments);
        }
        if bent && !(arrange::adds_up(&points, &segments, JOIN) && arrange::apart(&points, &regions, JOIN)) {
            return Err(untold());
        }
        let mut numbers: HashMap<(u32, u32), usize> = HashMap::new();
        segments.iter().enumerate().for_each(|(i, s)| _ = numbers.entry(*s).or_insert(i));
        let segment_of = |a: u32, b: u32| numbers.get(&(a.min(b), a.max(b))).copied();
        // In the order their boundaries were drawn, as Fusion has them. Regions that share all
        // their curves have no order to go by there; from the right, here.
        let mut out: Vec<(Vec<usize>, Found)> = Vec::new();
        for region in regions {
            let mut drawn: Vec<usize> = Vec::new();
            let mut loops: Vec<Loop<Curve>> = Vec::new();
            let mut names: Vec<String> = Vec::new();
            let mut sides: Vec<Side> = Vec::new();
            let mut order: Vec<Vec<(String, bool)>> = Vec::new();
            let (mut whole, mut free) = (Vec::new(), false);
            let mut chains: Vec<Vec<(usize, bool)>> = Vec::new();
            for ring in region.loops() {
                let mut chain: Vec<(usize, bool)> = Vec::new();
                for i in 0..ring.len() {
                    let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                    let Some(s) = segment_of(a, b) else { continue };
                    let (piece, forward) = owner[s];
                    let step = (piece, forward == (a < b));
                    if chain.last() != Some(&step) {
                        chain.push(step);
                    }
                }
                if chain.len() > 1 && chain.first() == chain.last() {
                    chain.pop();
                }
                free |= chain.iter().any(|(piece, _)| curves[pieces[*piece].source].0.shape.is_free());
                chains.push(chain);
            }
            for chain in chains {
                // Neighbouring pieces of one curve are one side.
                let mut curves_out: Vec<(usize, Vec<Curve>)> = Vec::new();
                let mut round: Vec<(String, bool)> = Vec::new();
                let mut exact: Vec<(usize, Stretch)> = Vec::new();
                for (piece, forward) in chain {
                    let piece_of = &pieces[piece];
                    let source = piece_of.source;
                    // A boundary runs with its region on the left.
                    sides.push(Side { stretch: piece, curve: curves[source].0.id.clone(), left: forward });
                    let mut stretch = piece_of.stretch.clone();
                    let mut parts = match piece_of.curve() {
                        Some(curve) if !free => vec![curve],
                        _ => stretch.chords(&piece_of.cuts),
                    };
                    if !forward {
                        std::mem::swap(&mut stretch.from, &mut stretch.to);
                        parts = parts.iter().rev().map(Curve::reversed).collect();
                    }
                    if free && !exact.last_mut().is_some_and(|(s, last)| *s == source && last.join(&stretch)) {
                        exact.push((source, stretch));
                    }
                    match curves_out.last_mut() {
                        Some((s, last)) if *s == source => *last = joined(std::mem::take(last), parts, free),
                        _ => {
                            curves_out.push((source, parts));
                            round.push((curves[source].0.id.clone(), forward));
                        }
                    }
                }
                if curves_out.len() > 1 && curves_out[0].0 == curves_out[curves_out.len() - 1].0 {
                    let (_, tail) = curves_out.remove(curves_out.len() - 1);
                    curves_out[0].1 = joined(tail, std::mem::take(&mut curves_out[0].1), free);
                    round.pop();
                }
                if let [(first, start), .., (last, end)] = &mut exact[..]
                    && first == last
                    && end.join(start)
                {
                    *start = end.clone();
                    exact.pop();
                }
                order.push(round);
                if loops.is_empty() {
                    drawn.extend(curves_out.iter().map(|(source, _)| *source));
                    drawn.sort_unstable();
                }
                let named = |source: usize| -> Label { label(&curves[source].0.id).as_str().into() };
                if free {
                    whole.push(exact.into_iter().map(|(source, stretch)| (stretch, named(source))).collect());
                }
                let mut out = Vec::new();
                for (source, parts) in curves_out {
                    names.push(curves[source].0.id.clone());
                    let label = named(source);
                    out.extend(parts.into_iter().map(|curve| (curve, label.clone())));
                }
                loops.push(out);
            }
            // Lines and arcs have to end where the next begins to make a solid. `exact` sees to the others.
            let joined = |l: &Loop<Curve>| {
                (0..l.len()).all(|i| l[i].0.at(1.0).dist(l[(i + 1) % l.len()].0.at(0.0)) < 2.0 * JOIN)
            };
            if bent && !free && !loops.iter().all(joined) {
                return Err(untold());
            }
            names.sort();
            names.dedup();
            let shape: Vec<Vec<V2>> = region.loops().map(|l| l.iter().map(|&v| points[v as usize]).collect()).collect();
            let Some(mut inside) = arrange::interior_point(&shape) else {
                if bent {
                    return Err(untold());
                }
                continue;
            };
            if free {
                // Between two curves close to each other what is between the straight pieces is beside it.
                let mut own: Vec<usize> = sides.iter().map(|side| side.stretch).collect();
                own.sort_unstable();
                own.dedup();
                let level = |&i: &usize| pieces[i].stretch.level(&pieces[i].cuts, inside.y);
                let mut across: Vec<f64> = own.iter().flat_map(level).collect();
                across.sort_by(f64::total_cmp);
                let widest = across.as_chunks::<2>().0.iter().max_by(|p, q| (p[1] - p[0]).total_cmp(&(q[1] - q[0])));
                inside.x = widest.map_or(inside.x, |[from, to]| 0.5 * (from + to));
            }
            // An arc goes a little further than the straight segments it is taken as.
            let corner = |far: fn(f64, f64) -> f64| {
                let p = shape.iter().flatten().fold(inside, |p, q| v2(far(p.x, q.x), far(p.y, q.y)));
                inside + (p - inside) * 1.01
            };
            let bounds = [corner(f64::min), corner(f64::max)];
            out.push((
                drawn,
                Found {
                    profile: Profile::new(loops),
                    round: whole,
                    curves: names,
                    loops: order,
                    sides,
                    bounds,
                    inside,
                },
            ));
        }
        out.sort_by(|(p, a), (q, b)| p.cmp(q).then(b.inside.x.total_cmp(&a.inside.x)));
        Ok(out.into_iter().map(|(_, found)| found).collect())
    }
}

/// A part of a curve that lies on an earlier one, between two of its parameters.
struct Gone {
    from: f64,
    to: f64,
    by: usize,
}

/// What is left of a part that two curves share where the first of them is not gone itself. `on` finds where
/// the other is beside it.
fn left([from, to]: Part, gone: &[Gone], on: impl Fn(f64) -> f64) -> Vec<Part> {
    let mut out = vec![[from, to]];
    for g in gone {
        let beside = |t: f64| (t, on(t).clamp(from.1.min(to.1), from.1.max(to.1)));
        let rest = |[p, q]: Part| {
            let before = [p, if q.0 > g.from { beside(g.from) } else { q }];
            let after = [if p.0 < g.to { beside(g.to) } else { p }, q];
            [before, after].into_iter().filter(|[p, q]| q.0 - p.0 > 1e-6)
        };
        out = out.into_iter().flat_map(rest).collect();
    }
    out
}

fn untold() -> ModelError {
    ModelError::needs_fusion("Telling apart the regions of a sketch between curves that all but touch")
}

/// The profile that a reference without loops means: the one with the same curves round it, or when a
/// sketch has several of those, the one nearest the remembered point.
fn pick<'a>(found: &'a [Found], curves: &[String], at: V2) -> Option<&'a Found> {
    let same = found.iter().filter(|f| f.curves == curves);
    same.min_by(|p, q| p.miss(at).total_cmp(&q.miss(at))).or_else(|| found.iter().find(|f| f.has(at)))
}

/// Two neighbouring parts of one curve as one, which can be many short lines.
fn joined(mut a: Vec<Curve>, b: Vec<Curve>, free: bool) -> Vec<Curve> {
    if free {
        a.extend(b);
        return a;
    }
    a.iter().zip(&b).map(|(a, b)| join(a, b)).collect()
}

fn join(a: &Curve, b: &Curve) -> Curve {
    match (*a, *b) {
        (Curve::Line { a, .. }, Curve::Line { b, .. }) => Curve::Line { a, b },
        (Curve::Arc { c, r, start, sweep }, Curve::Arc { sweep: more, .. }) => {
            Curve::Arc { c, r, start, sweep: sweep + more }
        }
        _ => *a,
    }
}

#[cfg(test)]
mod tests {
    use mahito_kernel::build::tangents;

    use super::*;

    fn sketch() -> Sketch {
        Sketch::new(PlaneRef::Origin("XY".into()))
    }

    fn rectangle(s: &mut Sketch, w: f64, h: f64) -> Vec<String> {
        let p: Vec<String> =
            [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].iter().map(|&(x, y)| s.add_point(v2(x, y))).collect();
        (0..4).map(|i| s.add_curve(Shape::Line { start: p[i].clone(), end: p[(i + 1) % 4].clone() })).collect()
    }

    fn rule(s: &mut Sketch, rule: Rule, on: &[&str]) {
        let id = s.fresh("k");
        let on = on.iter().map(|x| (*x).to_owned()).collect();
        s.constraints.push(Constraint { id, rule, on, strength: None });
    }

    fn dim(s: &mut Sketch, measure: Measure, on: &[&str]) {
        s.dimensions.push(Dimension {
            value: Quantity::default(),
            measure,
            on: on.iter().map(|x| (*x).to_owned()).collect(),
            text: [0.0; 2],
            way: None,
        });
    }

    #[test]
    fn a_dimensioned_rectangle_follows_its_dimensions() {
        let mut s = sketch();
        let l = rectangle(&mut s, 4.0, 2.0);
        for (i, r) in [Rule::Horizontal, Rule::Vertical, Rule::Horizontal, Rule::Vertical].into_iter().enumerate() {
            rule(&mut s, r, &[&l[i]]);
        }
        rule(&mut s, Rule::Coincident, &["p1", "p0"]);
        dim(&mut s, Measure::DistanceX, &["p1", "p2"]);
        dim(&mut s, Measure::Distance, &["p2", "p3"]);
        assert_eq!(s.freedom(&[4.0, 2.0]), Ok(0));
        s.solve(&[7.5, 3.25]).unwrap();
        assert!(s.at("p3").dist(v2(7.5, 3.25)) < 1e-10);
        assert!((s.read(Measure::Distance, &["p1".into(), "p3".into()]).unwrap() - 7.5f64.hypot(3.25)).abs() < 1e-10);
        // Saying it again adds nothing, and saying otherwise cannot be done.
        let before = s.clone();
        dim(&mut s, Measure::DistanceX, &["p4", "p3"]);
        assert!(s.adds_to(&before, &[7.5, 3.25, 7.5]).unwrap_err().error.message.contains("already"));
        assert!(s.solve(&[7.5, 3.25, 8.0]).is_err());
    }

    #[test]
    fn tangent_equal_and_symmetric() {
        let mut s = sketch();
        let l = rectangle(&mut s, 4.0, 2.0);
        s.points.iter_mut().for_each(|p| p.fixed = true);
        let c = s.add_point(v2(1.1, 0.8));
        let circle = s.add_curve(Shape::Circle { centre: c.clone(), radius: 0.6 });
        rule(&mut s, Rule::Tangent, &[&l[0], &circle]);
        rule(&mut s, Rule::Tangent, &[&circle, &l[3]]);
        dim(&mut s, Measure::Radius, &[&circle]);
        s.solve(&[0.75]).unwrap();
        assert!(s.at(&c).dist(v2(0.75, 0.75)) < 1e-10);
        let d = s.add_point(v2(3.0, 1.2));
        let other = s.add_curve(Shape::Circle { centre: d.clone(), radius: 0.2 });
        rule(&mut s, Rule::Equal, &[&circle, &other]);
        let (a, b) = (s.add_point(v2(2.0, 0.0)), s.add_point(v2(2.0, 2.0)));
        s.points.iter_mut().filter(|p| p.id == a || p.id == b).for_each(|p| p.fixed = true);
        let axis = s.add_curve(Shape::Line { start: a, end: b });
        rule(&mut s, Rule::Symmetry, &[&c, &d, &axis]);
        s.solve(&[0.75]).unwrap();
        assert!(s.at(&d).dist(v2(3.25, 0.75)) < 1e-9, "{:?}", s.at(&d));
        assert!(
            matches!(s.curve(&other).unwrap().shape, Shape::Circle { radius, .. } if (radius - 0.75).abs() < 1e-10)
        );
    }

    /// As measured in Fusion.
    #[test]
    fn a_point_in_the_middle_of_a_circle_goes_to_its_left() {
        let mut s = sketch();
        let centre = s.add_point(v2(2.0, 3.0));
        let c = s.add_curve(Shape::Circle { centre, radius: 1.5 });
        let p = s.add_point(v2(2.0, 3.0));
        rule(&mut s, Rule::Coincident, &[&p, &c]);
        s.solve(&[]).unwrap();
        assert!(s.at(&p).dist(v2(0.5, 3.0)) < 1e-9, "{:?}", s.at(&p));
        assert!(matches!(s.curve(&c).unwrap().shape, Shape::Circle { radius, .. } if radius == 1.5));
    }

    /// Documents from before that have such a circle, and open as they were.
    #[test]
    fn what_shrank_to_nothing_stays() {
        let mut s = sketch();
        let at = [
            (0.7888634932065748, 0.22977521613636442),
            (0.7888634935320081, 0.22977521583250848),
            (0.7888634933628633, 0.22977521579666668),
            (1.1050959587340818, 3.9675713234114434),
            (0.7888634932065748, 0.22977521613636442),
        ];
        let [centre, start, end, far, p] = at.map(|(x, y)| s.add_point(v2(x, y)));
        s.points[1].fixed = true;
        let c = s.add_curve(Shape::Arc { centre, start, end });
        let l = s.add_curve(Shape::Line { start: p.clone(), end: far });
        rule(&mut s, Rule::Coincident, &[&p, &c]);
        rule(&mut s, Rule::Tangent, &[&l, &c]);
        let before = s.clone();
        s.solve(&[]).unwrap();
        for (is, was) in s.points.iter().zip(&before.points) {
            assert!((0..2).all(|i| (is.at[i] - was.at[i]).abs() < 1e-9), "{is:?} was {was:?}");
        }
    }

    #[test]
    fn profiles_of_overlapping_curves() {
        let mut s = sketch();
        rectangle(&mut s, 4.0, 2.0);
        let c = s.add_point(v2(4.0, 1.0));
        s.add_curve(Shape::Circle { centre: c, radius: 0.5 });
        let inner = s.add_point(v2(1.0, 1.0));
        s.add_curve(Shape::Circle { centre: inner, radius: 0.5 });
        let mut areas: Vec<f64> = s.profiles(str::to_owned).unwrap().iter().map(|f| f.profile.area()).collect();
        areas.sort_by(f64::total_cmp);
        let half = PI * 0.125;
        let wanted = [half, half, 2.0 * half, 8.0 - 3.0 * half];
        assert_eq!(areas.len(), 4);
        for (a, w) in areas.iter().zip(wanted) {
            assert!((a - w).abs() < 1e-9, "{areas:?}");
        }
    }

    #[test]
    fn a_slot_is_one_smooth_profile() {
        let mut s = sketch();
        let p: Vec<String> = [(0.0, -1.0), (3.0, -1.0), (3.0, 1.0), (0.0, 1.0), (3.0, 0.0)]
            .iter()
            .map(|&(x, y)| s.add_point(v2(x, y)))
            .collect();
        s.add_curve(Shape::Line { start: p[0].clone(), end: p[1].clone() });
        s.add_curve(Shape::Arc { centre: p[4].clone(), start: p[1].clone(), end: p[2].clone() });
        s.add_curve(Shape::Line { start: p[2].clone(), end: p[3].clone() });
        s.add_curve(Shape::Arc { centre: "p0".into(), start: p[3].clone(), end: p[0].clone() });
        let found = s.profiles(str::to_owned).unwrap();
        assert_eq!(found.len(), 1);
        let curves: Vec<_> = found[0].profile.curves().filter_map(|(c, _)| c.plain()).collect();
        assert_eq!(curves.len(), 4);
        let smooth = |a: &Curve, b: &Curve| tangents(a).1.dist(tangents(b).0) < 1e-6;
        assert!((0..4).all(|i| smooth(&curves[i], &curves[(i + 1) % 4])));
        assert!((found[0].profile.area() - 6.0 - PI).abs() < 1e-9);
    }
}
