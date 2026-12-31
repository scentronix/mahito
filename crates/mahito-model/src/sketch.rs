//! Sketches: points and curves in a plane, held by constraints and dimensions.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use mahito_kernel::arrange;
use mahito_kernel::build::{Curve, profile_contains};
use mahito_kernel::{Loop, Profile, V2, v2};
use serde::{Deserialize, Serialize};

use crate::doc::{EdgeRef, PlaneRef, ProfileRef, Quantity};
use crate::units::Kind;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    pub plane: PlaneRef,
    /// The first point is the origin, which never moves.
    pub points: Vec<Point>,
    pub curves: Vec<Entity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<Constraint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<Dimension>,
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

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    #[serde(flatten)]
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "is_false")]
    pub construction: bool,
    /// The edge this curve is the projection of. It follows the edge and is not solved for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected: Option<EdgeRef>,
}

/// Curves name their points. An arc runs counter-clockwise from `start` to `end`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "lowercase")]
pub enum Shape {
    Line { start: String, end: String },
    Circle { centre: String, radius: f64 },
    Arc { centre: String, start: String, end: String },
}

impl Shape {
    pub fn points(&self) -> Vec<&String> {
        match self {
            Shape::Line { start, end } => vec![start, end],
            Shape::Circle { centre, .. } => vec![centre],
            Shape::Arc { centre, start, end } => vec![centre, start, end],
        }
    }
}

/// `on` names points and curves by id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Constraint {
    pub id: String,
    pub rule: Rule,
    pub on: Vec<String>,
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
}

impl Measure {
    pub fn kind(self) -> Kind {
        if self == Measure::Angle { Kind::Angle } else { Kind::Length }
    }
}

pub fn origin() -> Point {
    Point { id: "p0".into(), at: [0.0, 0.0], fixed: true }
}

impl Sketch {
    pub fn new(plane: PlaneRef) -> Sketch {
        Sketch {
            plane,
            points: vec![origin()],
            curves: Vec::new(),
            constraints: Vec::new(),
            dimensions: Vec::new(),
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
        self.curves.push(Entity { id: id.clone(), shape, construction: false, projected: None });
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

    /// The exact curve an entity draws.
    pub fn geometry(&self, entity: &Entity) -> Curve {
        match &entity.shape {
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
        }
    }

    /// Removes a curve or point with whatever depended on it.
    pub fn remove(&mut self, id: &str) {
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
}

impl System {
    fn p(&self, i: usize) -> V2 {
        v2(self.x[i], self.x[i + 1])
    }

    fn size(&self, s: Size) -> f64 {
        match s {
            Size::Value(i) => self.x[i],
            Size::Reach(c, p) => self.p(c).dist(self.p(p)),
        }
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
        }
    }

    fn touches(&self, row: &Row) -> Vec<usize> {
        let mut out = Vec::with_capacity(8);
        let mut point = |i: usize| out.extend([i, i + 1]);
        let mut sizes = Vec::new();
        match row {
            Row::Same(i, j) | Row::Gap(i, j, _) => return vec![*i, *j],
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
        }
        for size in sizes {
            match size {
                Size::Value(i) => out.push(i),
                Size::Reach(c, p) => out.extend([c, c + 1, p, p + 1]),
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
                Row::OffLine { a, b, .. } | Row::TouchLine { a, b, .. } => [[a, b]; 2],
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
        let held: Vec<&String> =
            self.curves.iter().filter(|c| c.projected.is_some()).flat_map(|c| c.shape.points()).collect();
        for p in &self.points {
            x.extend(p.at);
            let loose = !p.fixed && !held.contains(&&p.id);
            free.extend([loose, loose]);
        }
        let mut radii = Vec::new();
        for c in &self.curves {
            if let Shape::Circle { radius, .. } = c.shape {
                radii.push((c.id.as_str(), x.len()));
                x.push(radius);
                free.push(c.projected.is_none());
            }
        }
        let mut s = System { x, free, rows: Vec::new(), ways: Vec::new(), leads: Vec::new(), ran: Vec::new() };
        let point = |id: &str| self.points.iter().position(|p| p.id == id).map(|i| i * 2);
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
        let mut rows = Vec::new();
        for c in &self.curves {
            if let Shape::Arc { centre, start, end } = &c.shape {
                rows.push(Row::SameSize(
                    Size::Reach(need(centre)?, need(start)?),
                    Size::Reach(need(centre)?, need(end)?),
                ));
            }
        }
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
                (Rule::Concentric, [k, l]) => pair(&mut rows, round(k)?.0, round(l)?.0),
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
        s.rows = rows;
        s.ways = settled;
        s.leads = leads;
        Ok(s)
    }

    /// Moves the points and radii so that every constraint and dimension holds.
    pub fn solve(&mut self, values: &[f64]) -> Result<(), String> {
        if self.constraints.is_empty() && self.dimensions.is_empty() {
            return Ok(());
        }
        let mut s = self.system(values)?;
        s.approach().and_then(|()| s.solve()).map_err(|worst| {
            format!(
                "The sketch cannot satisfy all its constraints and dimensions at once (off by {:.3} mm).",
                worst * 10.0
            )
        })?;
        // What is measured from a line that runs the other way now is on the other side of it.
        let turned: Vec<bool> = self
            .dimensions
            .iter()
            .map(|d| {
                let lines = d.on.iter().filter_map(|id| match self.curve(id).map(|c| &c.shape) {
                    Some(Shape::Line { start, end }) => {
                        Some([start, end].map(|p| self.points.iter().position(|q| q.id == *p).unwrap_or(0) * 2))
                    }
                    _ => None,
                });
                let turned = |[a, b]: [usize; 2]| s.turned(a, b);
                match d.measure {
                    Measure::Offset => lines.take(1).any(turned),
                    Measure::Angle => lines.filter(|l| turned(*l)).count() == 1,
                    _ => false,
                }
            })
            .collect();
        for ((d, way), turned) in self.dimensions.iter_mut().zip(&s.ways).zip(turned) {
            let other = if d.measure == Measure::Angle { 2 } else { 1 };
            d.way = way.map(|way| if turned { way ^ other } else { way });
        }
        let mut at = 0;
        for p in &mut self.points {
            p.at = [s.x[at], s.x[at + 1]];
            at += 2;
        }
        for c in &mut self.curves {
            if let Shape::Circle { radius, .. } = &mut c.shape {
                *radius = s.x[at].abs();
                at += 1;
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
    pub fn adds_to(&self, before: &Sketch, values: &[f64]) -> Result<(), String> {
        let mut solved = self.clone();
        solved.solve(values)?;
        let left = solved.freedom(values)?;
        let without =
            Sketch { constraints: before.constraints.clone(), dimensions: before.dimensions.clone(), ..solved };
        if without.freedom(&values[..before.dimensions.len()])? > left {
            Ok(())
        } else {
            Err("The sketch holds that already: another rule would only repeat the ones it has.".into())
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
        let arcs = s.rows.iter().position(|r| !matches!(r, Row::SameSize(..))).ok_or("Nothing to measure.")?;
        Ok(match &s.rows[arcs] {
            Row::Size(size, _) if measure == Measure::Diameter => 2.0 * s.size(*size),
            row => s.residual(row).abs(),
        })
    }

    /// The angle between two lines, in the one of the four quadrants they make that holds `text`.
    pub fn angle_at(&self, on: &[String], text: V2) -> Result<f64, String> {
        let line = |id: &String| match self.curve(id).map(|c| self.geometry(c)) {
            Some(Curve::Line { a, b }) => Ok((a, (b - a).unit())),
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
        for c in &mut self.curves {
            match &mut c.shape {
                Shape::Line { start, end } => [start, end].into_iter().for_each(swap),
                Shape::Circle { centre, .. } => swap(centre),
                Shape::Arc { centre, start, end } => [centre, start, end].into_iter().for_each(swap),
            }
        }
        self.constraints.iter_mut().flat_map(|c| &mut c.on).for_each(swap);
        self.dimensions.iter_mut().flat_map(|d| &mut d.on).for_each(swap);
        self.constraints.retain(|c| !(c.rule == Rule::Coincident && c.on[0] == c.on[1]));
        self.points.retain(|p| p.id != gone);
    }
}

// --- profiles ----------------------------------------------------------------------------------

/// A closed region of a sketch: its boundary, and the curves that make it up.
#[derive(Clone, Debug)]
pub struct Found {
    pub profile: Profile,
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

    /// The centroid of a profile, from Green's theorem over its curves.
    pub fn centroid(&self) -> V2 {
        const NODES: [(f64, f64); 5] = [
            (0.046_910_077_030_668, 0.118_463_442_528_094_5),
            (0.230_765_344_947_158_5, 0.239_314_335_249_683_2),
            (0.5, 0.284_444_444_444_444_4),
            (0.769_234_655_052_841_5, 0.239_314_335_249_683_2),
            (0.953_089_922_969_332, 0.118_463_442_528_094_5),
        ];
        let (mut area, mut sum) = (0.0, v2(0.0, 0.0));
        for (curve, _) in self.profile.curves() {
            const PARTS: usize = 8;
            for part in 0..PARTS {
                for (x, w) in NODES {
                    let t = (part as f64 + x) / PARTS as f64;
                    let p = curve.at(t);
                    let d = match curve {
                        Curve::Line { a, b } => *b - *a,
                        Curve::Arc { c, sweep, .. } => (p - *c).left() * *sweep,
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

/// Two curve ends this close are joined.
const JOIN: f64 = 2e-6;

impl Sketch {
    /// Every region the sketch's curves enclose. `label` names the side face a curve sweeps.
    pub fn profiles(&self, label: impl Fn(&str) -> String) -> Vec<Found> {
        self.regions(|_| true, label)
    }

    /// The regions that each of a feature's references means, and whether it is as it was; none for one
    /// that is lost, which the feature goes on without.
    ///
    /// Those that share curves are looked for among the regions that their curves make, and other curves
    /// count for nothing. As in Fusion, one is found by any piece of its boundary that is still there.
    pub fn meant(&self, refs: &[&ProfileRef], label: impl Fn(&str) -> String) -> Vec<(Vec<Found>, bool)> {
        let mut out = vec![(Vec::new(), false); refs.len()];
        let at = |r: &ProfileRef| v2(r.at[0], r.at[1]);
        if refs.iter().any(|r| r.loops.is_empty()) {
            let all = self.profiles(&label);
            for (r, out) in refs.iter().zip(&mut out) {
                out.0.extend(pick(&all, &r.curves, at(r)).cloned());
            }
            return out;
        }
        for group in grouped(refs, |a, b| a.curves.iter().any(|c| b.curves.contains(c))) {
            let among = |id: &str| group.iter().any(|&i| refs[i].curves.iter().any(|c| c == id));
            let found = self.regions(among, &label);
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
                let mut own = self.regions(|id| r.curves.iter().any(|c| c == id), &label);
                let sides = stays_of(r);
                own.retain(|f| {
                    f.sides.iter().all(|s| sides.iter().any(|&(c, left, _)| c == s.curve && left == s.left))
                });
                out[i].0 = own;
            }
        }
        // The last resort is the remembered point.
        if out.iter().all(|(found, _)| found.is_empty()) {
            let all = self.profiles(&label);
            for (r, out) in refs.iter().zip(&mut out) {
                out.0.extend(all.iter().find(|f| f.has(at(r))).cloned());
            }
        }
        out
    }

    /// Finds the references of a group by the pieces of their boundaries.
    fn follow(
        &self,
        refs: &[&ProfileRef],
        group: &[usize],
        found: &[Found],
        turned: bool,
        out: &mut [(Vec<Found>, bool)],
    ) {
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
        for &i in group {
            let (r, mut own) = (refs[i], stays_of(refs[i]));
            forget(&mut own);
            let same = |all: &Vec<Stay>| own.iter().filter(|stay| all.contains(stay)).count();
            let most = there.iter().map(|(_, all)| same(all)).max().unwrap_or(0);
            if most == 0 {
                continue;
            }
            let far = |k: usize| (taken.contains(&(&r.loops, k)), there[k].0.miss(v2(r.at[0], r.at[1])));
            let best = (0..there.len())
                .filter(|&k| same(&there[k].1) == most)
                .min_by(|&p, &q| far(p).0.cmp(&far(q).0).then(far(p).1.total_cmp(&far(q).1)));
            if let Some(k) = best {
                taken.push((&r.loops, k));
                out[i] = (vec![there[k].0.clone()], most == own.len());
            }
        }
    }

    /// References to picked regions, all found at the same time, that mean exactly those: the curves that
    /// have them on one side only somewhere part the sketch into regions that are picked or not, and each
    /// that is gets its own.
    pub fn refer(&self, sketch: &str, mut picked: Vec<Found>) -> Vec<ProfileRef> {
        let mut seen: Vec<V2> = Vec::new();
        picked.retain(|p| {
            let new = !seen.contains(&p.inside);
            seen.push(p.inside);
            new
        });
        let outlines = Outline::round(picked.clone());
        let round: Vec<&String> = outlines.iter().flat_map(|o| o.outer.values()).collect();
        if !picked.iter().flat_map(|p| &p.curves).all(|c| round.contains(&c)) {
            let mut cells = self.regions(|id| round.iter().any(|c| *c == id), str::to_owned);
            picked = picked.iter().flat_map(|p| cells.extract_if(.., |c| c.covers(p)).collect::<Vec<_>>()).collect();
        }
        picked.iter().map(|cell| cell.refer_exactly(sketch)).collect()
    }

    /// Makes one region of those that touch or overlap, without the curves between them.
    pub fn together(&self, found: &[Found], label: impl Fn(&str) -> String) -> Vec<Found> {
        let near = |a: &Found, b: &Found| {
            let apart = |p: [V2; 2], q: [V2; 2]| p[1].x < q[0].x || p[1].y < q[0].y;
            !apart(a.bounds, b.bounds) && !apart(b.bounds, a.bounds)
        };
        let one = |group: Vec<usize>| {
            let found: Vec<&Found> = group.iter().map(|&i| &found[i]).collect();
            if let [alone] = found[..] {
                return vec![alone.clone()];
            }
            let among = |id: &str| found.iter().any(|f| f.curves.iter().any(|c| c == id));
            let mut all = self.regions(among, &label);
            let pieces = found.iter().flat_map(|f| all.extract_if(.., |p| f.covers(p)).collect::<Vec<_>>()).collect();
            let one = |o: Outline| {
                if o.regions.len() == 1 {
                    return o.regions;
                }
                let mut whole = self.regions_within(among, |stretch| o.outer.contains_key(&stretch), &label);
                whole.retain(|w| o.regions.iter().any(|piece| w.covers(piece)));
                whole
            };
            Outline::round(pieces).into_iter().flat_map(one).collect()
        };
        grouped(found, near).into_iter().flat_map(one).collect()
    }

    /// The regions that some of the curves enclose.
    fn regions(&self, among: impl Fn(&str) -> bool, label: impl Fn(&str) -> String) -> Vec<Found> {
        self.regions_within(among, |_| true, label)
    }

    /// The same, of only some of the stretches that those curves cut each other into.
    fn regions_within(
        &self,
        among: impl Fn(&str) -> bool,
        within: impl Fn(usize) -> bool,
        label: impl Fn(&str) -> String,
    ) -> Vec<Found> {
        let curves: Vec<(&Entity, Curve)> = self
            .curves
            .iter()
            .filter(|c| !c.construction && among(&c.id))
            .map(|c| (c, self.geometry(c)))
            .filter(|(_, g)| !g.is_empty())
            .collect();
        // Cut the curves where they meet.
        let mut stops: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; curves.len()];
        for i in 0..curves.len() {
            for j in i + 1..curves.len() {
                for (t, u) in crossings(&curves[i].1, &curves[j].1) {
                    stops[i].push(t);
                    stops[j].push(u);
                }
            }
        }
        let mut points: Vec<V2> = Vec::new();
        let mut weld = |p: V2| -> u32 {
            match points.iter().position(|q| q.dist(p) < JOIN) {
                Some(i) => i as u32,
                None => {
                    points.push(p);
                    points.len() as u32 - 1
                }
            }
        };
        // Each piece as short straight segments, so the regions can be found among polygons.
        struct Piece {
            source: usize,
            curve: Curve,
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut segments: Vec<(u32, u32)> = Vec::new();
        let mut owner: Vec<(usize, bool)> = Vec::new();
        for (source, ((_, curve), stops)) in curves.iter().zip(&mut stops).enumerate() {
            stops.sort_by(f64::total_cmp);
            let slack = JOIN / curve.len();
            stops.dedup_by(|b, a| *b - *a < slack);
            if let Some(last) = stops.last_mut()
                && 1.0 - *last < slack
            {
                *last = 1.0;
            }
            for w in stops.windows(2) {
                let piece = part(curve, w[0], w[1]);
                let n = match piece {
                    Curve::Line { .. } => 1,
                    Curve::Arc { sweep, .. } => ((sweep.abs() / (PI / 60.0)).ceil() as usize).max(3),
                };
                let ids: Vec<u32> = (0..=n).map(|i| weld(piece.at(i as f64 / n as f64))).collect();
                for w in ids.windows(2) {
                    let key = (w[0].min(w[1]), w[0].max(w[1]));
                    // Two curves on top of each other count once.
                    if w[0] != w[1] && within(pieces.len()) && !segments.contains(&key) {
                        segments.push(key);
                        owner.push((pieces.len(), w[0] < w[1]));
                    }
                }
                pieces.push(Piece { source, curve: piece });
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
        let segment_of = |a: u32, b: u32| segments.iter().position(|s| *s == (a.min(b), a.max(b)));
        // In the order their boundaries were drawn, as Fusion has them. Regions that share all
        // their curves have no order to go by there; from the right, here.
        let mut out: Vec<(Vec<usize>, Found)> = Vec::new();
        for region in regions {
            let mut drawn: Vec<usize> = Vec::new();
            let mut loops: Vec<Loop> = Vec::new();
            let mut names: Vec<String> = Vec::new();
            let mut sides: Vec<Side> = Vec::new();
            let mut order: Vec<Vec<(String, bool)>> = Vec::new();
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
                // Neighbouring pieces of one curve are one side.
                let mut curves_out: Vec<(usize, Curve)> = Vec::new();
                let mut round: Vec<(String, bool)> = Vec::new();
                for (piece, forward) in chain {
                    let Piece { source, curve } = &pieces[piece];
                    // A boundary runs with its region on the left.
                    sides.push(Side { stretch: piece, curve: curves[*source].0.id.clone(), left: forward });
                    let curve = if forward { *curve } else { curve.reversed() };
                    match curves_out.last_mut() {
                        Some((s, last)) if s == source => *last = joined(last, &curve),
                        _ => {
                            curves_out.push((*source, curve));
                            round.push((curves[*source].0.id.clone(), forward));
                        }
                    }
                }
                if curves_out.len() > 1 && curves_out[0].0 == curves_out[curves_out.len() - 1].0 {
                    let (_, tail) = curves_out.remove(curves_out.len() - 1);
                    curves_out[0].1 = joined(&tail, &curves_out[0].1);
                    round.pop();
                }
                order.push(round);
                if loops.is_empty() {
                    drawn.extend(curves_out.iter().map(|(source, _)| *source));
                    drawn.sort_unstable();
                }
                loops.push(
                    curves_out
                        .into_iter()
                        .map(|(source, curve)| {
                            let id = &curves[source].0.id;
                            names.push(id.clone());
                            (curve, label(id).as_str().into())
                        })
                        .collect(),
                );
            }
            names.sort();
            names.dedup();
            let shape: Vec<Vec<V2>> = region.loops().map(|l| l.iter().map(|&v| points[v as usize]).collect()).collect();
            let Some(inside) = arrange::interior_point(&shape) else { continue };
            // An arc goes a little further than the straight segments it is taken as.
            let corner = |far: fn(f64, f64) -> f64| {
                let p = shape.iter().flatten().fold(inside, |p, q| v2(far(p.x, q.x), far(p.y, q.y)));
                inside + (p - inside) * 1.01
            };
            let bounds = [corner(f64::min), corner(f64::max)];
            out.push((
                drawn,
                Found { profile: Profile::new(loops), curves: names, loops: order, sides, bounds, inside },
            ));
        }
        out.sort_by(|(p, a), (q, b)| p.cmp(q).then(b.inside.x.total_cmp(&a.inside.x)));
        out.into_iter().map(|(_, found)| found).collect()
    }
}

/// The profile that a reference without loops means: the one with the same curves round it, or when a
/// sketch has several of those, the one nearest the remembered point.
fn pick<'a>(found: &'a [Found], curves: &[String], at: V2) -> Option<&'a Found> {
    let same = found.iter().filter(|f| f.curves == curves);
    same.min_by(|p, q| p.miss(at).total_cmp(&q.miss(at))).or_else(|| found.iter().find(|f| f.has(at)))
}

fn joined(a: &Curve, b: &Curve) -> Curve {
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
        s.constraints.push(Constraint { id, rule, on: on.iter().map(|x| (*x).to_owned()).collect() });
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
        assert!(s.adds_to(&before, &[7.5, 3.25, 7.5]).unwrap_err().contains("already"));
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
        let mut areas: Vec<f64> = s.profiles(str::to_owned).iter().map(|f| f.profile.area()).collect();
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
        let found = s.profiles(str::to_owned);
        assert_eq!(found.len(), 1);
        let curves: Vec<_> = found[0].profile.curves().map(|(c, _)| *c).collect();
        assert_eq!(curves.len(), 4);
        let smooth = |a: &Curve, b: &Curve| tangents(a).1.dist(tangents(b).0) < 1e-6;
        assert!((0..4).all(|i| smooth(&curves[i], &curves[(i + 1) % 4])));
        assert!((found[0].profile.area() - 6.0 - PI).abs() < 1e-9);
    }
}
