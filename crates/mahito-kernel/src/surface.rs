//! The surfaces faces lie on, exactly. Facets only approximate a curved face; everything that is
//! reported or exported (positions, areas, volumes, edge curves) comes from here.

use std::sync::Arc;

use crate::math::{Frame, V2, V3, WELD, least_step, v2, v3};
use crate::nurbs::{self, Nurbs, SIDES};

#[derive(Clone, Debug, PartialEq)]
pub enum Surface {
    Plane {
        o: V3,
        n: V3,
    },
    Cylinder {
        o: V3,
        axis: V3,
        r: f64,
    },
    /// `o` is the apex, `axis` points the way the cone opens and `half` is the angle between the
    /// axis and the side.
    Cone {
        o: V3,
        axis: V3,
        half: f64,
    },
    Sphere {
        o: V3,
        r: f64,
    },
    Torus {
        o: V3,
        axis: V3,
        major: f64,
        minor: f64,
    },
    /// Its axis goes through `o`. `major` is the longer half axis of the ellipse, its length included, and
    /// `minor` how long the other one is.
    EllipticalCylinder {
        o: V3,
        axis: V3,
        major: V3,
        minor: f64,
    },
    /// Any other shape.
    Free(Arc<Nurbs>),
}

use Surface::*;

/// Surfaces nearer to each other than this are the same.
const T: f64 = 2e-6;

/// The parts of `p - o` along `axis` and away from it.
fn split(p: V3, o: V3, axis: V3) -> (f64, V3) {
    let d = p - o;
    let h = d.dot(axis);
    (h, d - axis * h)
}

fn parallel(a: V3, b: V3) -> bool {
    a.cross(b).len() < 1e-7
}

/// How far `p` is from an elliptical cylinder, below zero inside, and the unit normal at the nearest point.
#[inline(never)]
fn oval_foot(p: V3, o: V3, axis: V3, major: V3, minor: f64) -> (f64, V3) {
    let (d, long) = (p - o, major.len());
    let x = major * (1.0 / long);
    let y = axis.cross(x);
    let (u, v) = (d.dot(x), d.dot(y));
    let (e, f) = (long * long, minor * minor);
    // The nearest point is (e u / (t + e), f v / (t + f)) for the one t at which that is on the ellipse. From
    // below, Newton's method goes there without a step too far.
    let on = |t: f64| ((long * u / (t + e)).powi(2), (minor * v / (t + f)).powi(2));
    let least = (minor * v.abs() - f).max(long * u.abs() - e);
    let mut t = if on(0.0).0 + on(0.0).1 >= 1.0 { least.max(0.0) } else { least };
    if t + f < 1e-12 * f {
        // On the longer axis, so near the middle that the nearest points are beside it.
        let across = (u * long / (e - f)).clamp(-1.0, 1.0);
        let at = v2(long * across, (1.0 - across * across).sqrt() * minor * if v < 0.0 { -1.0 } else { 1.0 });
        let n = (x * (at.x / e) + y * (at.y / f)).unit();
        return (-at.dist(v2(u, v)), n);
    }
    for _ in 0..100 {
        let (a, b) = on(t);
        let next = (t + (a + b - 1.0) / (2.0 * (a / (t + e) + b / (t + f)))).max(least);
        let done = (next - t).abs() <= 1e-16 * (e + t.abs());
        t = next;
        if done {
            break;
        }
    }
    let n = v2(u / (t + e), v / (t + f));
    (t * n.len(), (x * n.x + y * n.y).unit())
}

// What a free-form surface does in the functions that run for every point of every edge. Kept out of
// them, so that they stay small and quick for the other surfaces.

#[inline(never)]
fn free_dist(s: &Nurbs, p: V3) -> f64 {
    s.off(p, &s.foot(p, None)).0
}

#[inline(never)]
fn free_normal(s: &Nurbs, p: V3) -> V3 {
    let foot = s.foot(p, None);
    s.normal_at(foot.u, foot.v)
}

#[inline(never)]
fn free_uv(s: &Nurbs, p: V3) -> (Option<f64>, f64) {
    let foot = s.foot(p, None);
    (Some(foot.u), foot.v)
}

#[inline(never)]
fn free_at(s: &Nurbs, u: f64, v: f64) -> (V3, f64) {
    let s = s.at(u, v);
    (s.p, s.du.cross(s.dv).len())
}

impl Surface {
    pub fn kind(&self) -> &'static str {
        match self {
            Plane { .. } => "Plane",
            Cylinder { .. } => "Cylinder",
            Cone { .. } => "Cone",
            Sphere { .. } => "Sphere",
            Torus { .. } => "Torus",
            EllipticalCylinder { .. } => "EllipticalCylinder",
            Free(_) => "NurbsSurface",
        }
    }

    pub fn is_plane(&self) -> bool {
        matches!(self, Plane { .. })
    }

    /// Whether it is one of those that an ellipse or a spline makes.
    pub fn is_free_or_oval(&self) -> bool {
        matches!(self, Surface::EllipticalCylinder { .. } | Surface::Free(_))
    }

    /// The surface itself if it is a free-form one.
    pub fn free(&self) -> Option<&Nurbs> {
        match self {
            Free(s) => Some(s),
            _ => None,
        }
    }

    /// The line a surface of revolution turns about.
    pub fn axis(&self) -> Option<(V3, V3)> {
        match *self {
            Cylinder { o, axis, .. } | Cone { o, axis, .. } | Torus { o, axis, .. } => Some((o, axis)),
            _ => None,
        }
    }

    /// Signed distance: positive on the side `normal` points to.
    pub fn dist(&self, p: V3) -> f64 {
        match *self {
            Free(ref s) => free_dist(s, p),
            Plane { o, n } => (p - o).dot(n),
            Cylinder { o, axis, r } => split(p, o, axis).1.len() - r,
            Cone { o, axis, half } => {
                let (h, out) = split(p, o, axis);
                out.len() * half.cos() - h * half.sin()
            }
            Sphere { o, r } => p.dist(o) - r,
            Torus { o, axis, major, minor } => {
                let (h, out) = split(p, o, axis);
                (out.len() - major).hypot(h) - minor
            }
            EllipticalCylinder { o, axis, major, minor } => oval_foot(p, o, axis, major, minor).0,
        }
    }

    /// Whether a point is on the surface. Unlike `dist` this knows both sides of a tube that reaches
    /// over its own axis.
    pub fn has(&self, p: V3, near: f64) -> bool {
        self.dist(p).abs() < near
            || matches!(*self, Torus { o, axis, major, minor } if {
                let (h, out) = split(p, o, axis);
                ((out.len() + major).hypot(h) - minor).abs() < near
            })
    }

    /// The unit normal at (the point of the surface nearest) `p`: away from the axis or centre.
    pub fn normal(&self, p: V3) -> V3 {
        match *self {
            Free(ref s) => free_normal(s, p),
            Plane { n, .. } => n,
            Cylinder { o, axis, .. } => split(p, o, axis).1.unit(),
            Cone { o, axis, half } => split(p, o, axis).1.unit() * half.cos() - axis * half.sin(),
            Sphere { o, .. } => (p - o).unit(),
            Torus { o, axis, major, .. } => {
                let (h, out) = split(p, o, axis);
                (out - out.unit() * major + axis * h).unit()
            }
            EllipticalCylinder { o, axis, major, minor } => oval_foot(p, o, axis, major, minor).1,
        }
    }

    /// The nearest point of the surface.
    pub fn project(&self, p: V3) -> V3 {
        if let Free(s) = self {
            return s.foot(p, None).p;
        }
        p - self.normal(p) * self.dist(p)
    }

    /// Whether two surfaces are the same set of points, and if so whether their normals agree. Of
    /// free-form ones only what lies over each other is asked.
    pub fn same(&self, other: &Surface) -> Option<bool> {
        match (self, other) {
            (Free(a), Free(b)) => {
                if Arc::ptr_eq(a, b) {
                    Some(true)
                } else {
                    a.same(b, T)
                }
            }
            (&Plane { o, n }, &Plane { o: o2, n: n2 }) => {
                (parallel(n, n2) && (o2 - o).dot(n).abs() < T && (o2 - o).dot(n2).abs() < T).then(|| n.dot(n2) > 0.0)
            }
            (&Cylinder { o, axis, r }, &Cylinder { o: o2, axis: a2, r: r2 }) => {
                (parallel(axis, a2) && (r - r2).abs() < T && split(o2, o, axis).1.len() < T).then_some(true)
            }
            (&Cone { o, axis, half }, &Cone { o: o2, axis: a2, half: h2 }) => {
                (o.dist(o2) < T && (half - h2).abs() < 1e-7 && axis.dist(a2) < 1e-7).then_some(true)
            }
            (&Sphere { o, r }, &Sphere { o: o2, r: r2 }) => (o.dist(o2) < T && (r - r2).abs() < T).then_some(true),
            (&Torus { o, axis, major, minor }, &Torus { o: o2, axis: a2, major: m2, minor: n2 }) => {
                (o.dist(o2) < T && parallel(axis, a2) && (major - m2).abs() < T && (minor - n2).abs() < T)
                    .then_some(true)
            }
            (
                &EllipticalCylinder { o, axis, major, minor },
                &EllipticalCylinder { o: o2, axis: a2, major: m2, minor: n2 },
            ) => {
                let turned = major.dist(m2).min(major.dist(-m2));
                (parallel(axis, a2) && split(o2, o, axis).1.len() < T && turned < T && (minor - n2).abs() < T)
                    .then_some(true)
            }
            _ => None,
        }
    }

    /// Whether a face can go over from one surface to one that is the `same`. Free-form ones end
    /// somewhere, and where they close each has its own seam.
    pub fn stands_for(&self, other: &Surface) -> bool {
        match (self, other) {
            (Free(a), Free(b)) => {
                a == b || a.closed() == [false; 2] && b.closed() == [false; 2] && a.covers(b, T) && b.covers(a, T)
            }
            _ => true,
        }
    }

    /// The surface moved by a frame read as a transform (a reflection is fine).
    pub fn moved(&self, by: &Frame) -> Surface {
        match *self {
            Free(ref s) => Free(Arc::new(s.moved(by))),
            Plane { o, n } => Plane { o: by.point(o), n: by.dir(n) },
            Cylinder { o, axis, r } => Cylinder { o: by.point(o), axis: by.dir(axis), r },
            Cone { o, axis, half } => Cone { o: by.point(o), axis: by.dir(axis), half },
            Sphere { o, r } => Sphere { o: by.point(o), r },
            Torus { o, axis, major, minor } => Torus { o: by.point(o), axis: by.dir(axis), major, minor },
            EllipticalCylinder { o, axis, major, minor } => {
                EllipticalCylinder { o: by.point(o), axis: by.dir(axis), major: by.dir(major), minor }
            }
        }
    }

    /// The surface `k` times as large, seen from a point.
    pub fn scaled(&self, about: V3, k: f64) -> Surface {
        let at = |p: V3| about + (p - about) * k;
        match *self {
            Free(ref s) => Free(Arc::new(s.scaled(about, k))),
            Plane { o, n } => Plane { o: at(o), n },
            Cylinder { o, axis, r } => Cylinder { o: at(o), axis, r: r * k },
            Cone { o, axis, half } => Cone { o: at(o), axis, half },
            Sphere { o, r } => Sphere { o: at(o), r: r * k },
            Torus { o, axis, major, minor } => Torus { o: at(o), axis, major: major * k, minor: minor * k },
            EllipticalCylinder { o, axis, major, minor } => {
                EllipticalCylinder { o: at(o), axis, major: major * k, minor: minor * k }
            }
        }
    }

    /// The surface `d` away along its normal, unless it shrinks to nothing or is one of an ellipse or a
    /// free-form one, which have none of a kind that is known here.
    pub fn offset(&self, d: f64) -> Option<Surface> {
        match *self {
            Free(_) | EllipticalCylinder { .. } => None,
            Plane { o, n } => Some(Plane { o: o + n * d, n }),
            Cylinder { o, axis, r } => (r + d > 1e-5).then_some(Cylinder { o, axis, r: r + d }),
            Cone { o, axis, half } => Some(Cone { o: o - axis * (d / half.sin()), axis, half }),
            Sphere { o, r } => (r + d > 1e-5).then_some(Sphere { o, r: r + d }),
            Torus { o, axis, major, minor } => (minor + d > 1e-5).then_some(Torus { o, axis, major, minor: minor + d }),
        }
    }

    /// Coordinates for the part of the surface around `near`.
    pub fn chart(&self, near: V3) -> Chart<'_> {
        let frame = match *self {
            Free(_) => Frame::WORLD,
            Plane { n, .. } => Frame::from_normal(self.project(near), n),
            Cylinder { o, axis, .. } | Cone { o, axis, .. } | Torus { o, axis, .. } => {
                let out = split(near, o, axis).1;
                let x = if out.len() < 1e-12 { axis.any_perpendicular() } else { out };
                Frame::new(o, axis, x)
            }
            // The equator runs through `near`, so the poles are nowhere near it.
            Sphere { o, .. } => {
                let x = (near - o).unit();
                Frame::new(o, x.any_perpendicular(), x)
            }
            EllipticalCylinder { o, axis, major, .. } => Frame::new(o, axis, major),
        };
        let v0 = match *self {
            Torus { major, .. } => {
                let p = frame.local(near);
                p.z.atan2(p.x.hypot(p.y) - major)
            }
            EllipticalCylinder { major, minor, .. } => {
                let p = frame.local(near);
                (p.y / minor).atan2(p.x / major.len())
            }
            _ => 0.0,
        };
        Chart { surface: self, frame, v0 }
    }
}

/// What a surface of revolution turns round its axis to make itself, in the plane of height along the
/// axis (x) and distance from it (y).
enum Outline {
    /// The points with `n · p = d`.
    Line {
        n: V2,
        d: f64,
    },
    Circle {
        c: V2,
        r: f64,
    },
}

fn outlines(surface: &Surface, o: V3, axis: V3) -> Vec<Outline> {
    match *surface {
        Free(_) | EllipticalCylinder { .. } => vec![],
        Plane { o: at, .. } => vec![Outline::Line { n: v2(1.0, 0.0), d: (at - o).dot(axis) }],
        Cylinder { r, .. } => vec![Outline::Line { n: v2(0.0, 1.0), d: r }],
        Cone { o: apex, axis: up, half } => {
            let n = v2(-half.sin() * up.dot(axis).signum(), half.cos());
            vec![Outline::Line { n, d: n.x * (apex - o).dot(axis) }]
        }
        Sphere { o: c, r } => vec![Outline::Circle { c: v2((c - o).dot(axis), 0.0), r }],
        Torus { o: c, major, minor, .. } => {
            let h = (c - o).dot(axis);
            [major, -major].map(|y| Outline::Circle { c: v2(h, y), r: minor }).into()
        }
    }
}

/// Where two outlines meet. Where they touch that is one place, whatever the rounding.
fn meetings(a: &Outline, b: &Outline) -> Vec<V2> {
    // Both ways from `foot` along the unit `way`, as far as leaves `r` from what is `away` from it.
    let both = |foot: V2, way: V2, r: f64, away: f64| {
        let square = r * r - away * away;
        if square < -1e-9 * r * r {
            return vec![];
        }
        let half = if square < 1e-12 * r * r { 0.0 } else { square.sqrt() };
        vec![foot + way * half, foot - way * half]
    };
    match (a, b) {
        (Outline::Line { n, d }, Outline::Line { n: m, d: e }) => {
            let det = n.x * m.y - n.y * m.x;
            if det.abs() < 1e-12 { vec![] } else { vec![v2(d * m.y - e * n.y, n.x * e - m.x * d) * (1.0 / det)] }
        }
        (Outline::Line { n, d }, Outline::Circle { c, r }) | (Outline::Circle { c, r }, Outline::Line { n, d }) => {
            let away = d - n.dot(*c);
            both(*c + *n * away, v2(-n.y, n.x), *r, away)
        }
        (Outline::Circle { c, r }, Outline::Circle { c: c2, r: r2 }) => {
            let between = *c2 - *c;
            let apart = between.len();
            if apart < 1e-9 {
                return vec![];
            }
            let way = between * (1.0 / apart);
            let away = (r * r - r2 * r2 + apart * apart) / (2.0 * apart);
            both(*c + way * away, v2(-way.y, way.x), *r, away)
        }
    }
}

/// The circles that two surfaces may have in common, as centre, axis and radius: those round an axis
/// that both have, and those round the tube of a torus. They are worked out from the surfaces alone,
/// because where surfaces only touch a point can be on both and still be well off the circle. Whether
/// both surfaces have all of it is for the caller to see.
pub fn circles_shared(surfaces: [&Surface; 2]) -> Vec<(V3, V3, f64)> {
    let [a, b] = surfaces;
    let axis = a.axis().or(b.axis()).or(match (a, b) {
        (Sphere { o, .. }, Plane { n, .. }) | (Plane { n, .. }, Sphere { o, .. }) => Some((*o, *n)),
        (Sphere { o, .. }, Sphere { o: o2, .. }) if o.dist(*o2) > 1e-9 => Some((*o, (*o2 - *o).unit())),
        _ => None,
    });
    let mut out = Vec::new();
    if let Some((o, axis)) = axis {
        for (one, two) in
            outlines(a, o, axis).iter().flat_map(|p| outlines(b, o, axis).into_iter().map(move |q| (p, q)))
        {
            out.extend(meetings(one, &two).into_iter().map(|p| (o + axis * p.x, axis, p.y.abs())));
        }
    }
    for (torus, other) in [(a, b), (b, a)] {
        let Torus { o, axis, major, minor } = *torus else { continue };
        // The ways from the middle of the torus to where the other surface has a tube circle too.
        let ways = match *other {
            Free(_) | EllipticalCylinder { .. } => vec![],
            Plane { n, .. } => vec![axis.cross(n)],
            Cylinder { o: at, axis: along, .. } | Cone { o: at, axis: along, .. } => vec![split(o, at, along).1],
            Sphere { o: c, .. } => {
                let (to, far) = ((c - o).unit(), c.dist(o));
                let cos = major / far;
                let sin = if cos * cos > 1.0 - 1e-12 { 0.0 } else { (1.0 - cos * cos).sqrt() };
                [sin, -sin].map(|sin| to * cos + axis.cross(to) * sin).into()
            }
            Torus { o: c, axis: up, .. } if parallel(axis, up) => vec![c - o],
            Torus { axis: up, .. } => vec![axis.cross(axis.cross(up))],
        };
        for way in ways.into_iter().filter(|way| way.len() > 1e-9).map(V3::unit) {
            out.extend([major, -major].map(|major| (o + way * major, axis.cross(way), minor)));
        }
    }
    out.retain(|(c, _, r)| *r > 1e-9 && c.len().is_finite());
    out
}

/// Coordinates on a patch of a surface: `u` round the axis (or along x), `v` along it. Their
/// cross direction, `u` then `v`, is the surface's normal.
pub struct Chart<'a> {
    surface: &'a Surface,
    frame: Frame,
    /// Where the angle of a torus's tube or of an ellipse is measured from, so that a small patch never wraps.
    v0: f64,
}

impl Chart<'_> {
    /// The coordinates of a point on the surface. `u` is `None` where it has no meaning: on the
    /// axis.
    pub fn uv(&self, p: V3) -> (Option<f64>, f64) {
        if let Free(s) = self.surface {
            return free_uv(s, p);
        }
        let q = self.frame.local(p);
        let out = q.x.hypot(q.y);
        let u = (out > 1e-9).then(|| q.y.atan2(q.x));
        match *self.surface {
            Plane { .. } | Free(_) => (Some(q.x), q.y),
            Cylinder { .. } | Cone { .. } => (u, q.z),
            Sphere { .. } => (u, q.z.atan2(out)),
            Torus { major, .. } => {
                let v = q.z.atan2(out - major) - self.v0;
                (u, v - (v / std::f64::consts::TAU).round() * std::f64::consts::TAU)
            }
            EllipticalCylinder { major, minor, .. } => {
                let u = (q.y / minor).atan2(q.x / major.len()) - self.v0;
                (Some(u - (u / std::f64::consts::TAU).round() * std::f64::consts::TAU), q.z)
            }
        }
    }

    /// The point at `(u, v)` and the area one unit of `du dv` covers there.
    pub fn at(&self, u: f64, v: f64) -> (V3, f64) {
        if let Free(s) = self.surface {
            return free_at(s, u, v);
        }
        let (s, c) = match self.surface {
            Plane { .. } => (0.0, 0.0),
            _ => u.sin_cos(),
        };
        let ring = |r: f64, z: f64| self.frame.point(v3(r * c, r * s, z));
        match *self.surface {
            Plane { .. } | Free(_) => (self.frame.at(V2 { x: u, y: v }), 1.0),
            Cylinder { r, .. } => (ring(r, v), r),
            Cone { half, .. } => (ring(v * half.tan(), v), v * half.tan() / half.cos()),
            Sphere { r, .. } => {
                let (sv, cv) = v.sin_cos();
                (ring(r * cv, r * sv), r * r * cv)
            }
            Torus { major, minor, .. } => {
                let (sv, cv) = (v + self.v0).sin_cos();
                let r = major + minor * cv;
                (ring(r, minor * sv), minor * r)
            }
            EllipticalCylinder { major, minor, .. } => {
                let ((s, c), major) = ((u + self.v0).sin_cos(), major.len());
                (self.frame.point(v3(major * c, minor * s, v)), (major * s).hypot(minor * c))
            }
        }
    }
}

/// Moves `p` onto all the surfaces at once: the exact place of a vertex or a point of an edge
/// that the facets put nearby.
pub fn settle(p: V3, surfaces: &[&Surface]) -> V3 {
    settle_near(p, surfaces, &[])
}

/// Where a point is on a free-form surface, if that is one and it is known.
pub(crate) type Place = Option<(f64, f64)>;

/// The same where it is known about where on the free-form ones that is. A point on a chord of a thin wall is
/// nearer to the other side of it.
pub(crate) fn settle_near(p: V3, surfaces: &[&Surface], places: &[Place]) -> V3 {
    if surfaces.iter().any(|s| s.free().is_some()) {
        return settle_free(p, surfaces, places);
    }
    let mut q = p;
    let mut rows = Vec::with_capacity(surfaces.len());
    let mut rhs = Vec::with_capacity(surfaces.len());
    for _ in 0..30 {
        rows.clear();
        rhs.clear();
        let mut worst: f64 = 0.0;
        for surface in surfaces {
            let d = surface.dist(q);
            worst = worst.max(d.abs());
            rows.push(surface.normal(q));
            rhs.push(-d);
        }
        if worst < 1e-13 {
            break;
        }
        let step = least_step(&rows, &rhs);
        if step.len() < 1e-15 {
            break;
        }
        q += step;
    }
    // Newton's method can wander off where surfaces barely meet. The facets were never wrong by
    // much, so a far-off answer is worse than none.
    if q.dist(p).is_finite() { q } else { p }
}

/// The places on these surfaces of a point that is on all of them, for what is a short way from it.
pub(crate) fn places(p: V3, surfaces: &[&Surface]) -> Vec<Place> {
    let foot = |s: &Nurbs| s.foot(p, None);
    surfaces.iter().map(|s| s.free().map(foot).map(|foot| (foot.u, foot.v))).collect()
}

/// The same where a free-form surface is among them. One that goes on smoothly in another does not cross
/// it at their border, so there the border itself is what the point is moved to. The same surface
/// twice stands for the seam where it closes.
fn settle_free(p: V3, surfaces: &[&Surface], places: &[Place]) -> V3 {
    // How far from a border a point can be that belongs on it, as a part of the surface's size.
    const REACH: f64 = 0.03;
    let mut near: Vec<(f64, f64)> = Vec::with_capacity(surfaces.len());
    let mut borders: Vec<(&Nurbs, nurbs::Side, f64)> = Vec::new();
    let mut done = vec![false; surfaces.len()];
    for (i, surface) in surfaces.iter().enumerate() {
        let Some(s) = surface.free() else {
            near.push((0.0, 0.0));
            continue;
        };
        let foot = s.foot(p, places.get(i).copied().flatten());
        near.push((foot.u, foot.v));
        let reach = REACH * s.size();
        // Where both ways round close, a point on the one seam can be near the other.
        let mut seams: Vec<(f64, nurbs::Side, f64)> = Vec::new();
        // And two halves of a dome have both their borders in common, which meet at its tip.
        let mut common: Vec<(f64, nurbs::Side, f64, usize)> = Vec::new();
        let known = |borders: &[(&Nurbs, nurbs::Side, f64)], side: nurbs::Side| {
            borders.iter().any(|(b, k, _)| std::ptr::eq(*b, s) && *k == side)
        };
        for side in SIDES.into_iter().filter(|side| !s.is_pole(*side)) {
            let (across, along) = if side.0 == 0 { (foot.du, foot.v) } else { (foot.dv, foot.u) };
            let (low, high) = s.range(side.0);
            let mut gap = ([foot.u, foot.v][side.0] - s.end(side)).abs();
            if s.closed()[side.0] {
                gap = gap.min(high - low - gap);
            }
            if gap * across.len() > 2.0 * reach {
                continue;
            }
            let (t, on) = s.foot_on(side, p, along);
            if on.p.dist(p) > reach {
                continue;
            }
            for (j, other) in surfaces.iter().enumerate().filter(|(j, _)| *j != i) {
                let seam = other.free().is_some_and(|o| std::ptr::eq(o, s));
                if seam && (side.1 || !s.closed()[side.0]) || !seam && s.closed()[side.0] {
                    continue;
                }
                if seam {
                    (done[i], done[j]) = (true, true);
                    seams.push((on.p.dist(p), side, t));
                } else if s.goes_on_in(side, t, other) {
                    (done[i], done[j]) = (true, true);
                    common.push((on.p.dist(p), side, t, j));
                }
            }
        }
        for &(far, side, t, j) in &common {
            let nearer = |c: &(f64, nurbs::Side, f64, usize)| c.3 == j && c.1.0 == side.0 && c.0.max(WELD) < far;
            if !common.iter().any(nearer) && !known(&borders, side) {
                borders.push((s, side, t));
            }
        }
        let least = seams.iter().map(|seam| seam.0).fold(f64::INFINITY, f64::min);
        for (_, side, t) in seams.into_iter().filter(|seam| seam.0 <= least.max(WELD)) {
            if !known(&borders, side) {
                borders.push((s, side, t));
            }
        }
    }
    let mut q = p;
    let (mut rows, mut rhs) = (Vec::new(), Vec::new());
    let mut last = f64::INFINITY;
    for _ in 0..30 {
        rows.clear();
        rhs.clear();
        let mut worst: f64 = 0.0;
        for (s, side, t) in &mut borders {
            let (at, on) = s.foot_on(*side, q, *t);
            *t = at;
            let along = if side.0 == 0 { on.dv } else { on.du };
            let x = along.any_perpendicular();
            let to = on.p - q;
            for n in [x, along.unit().cross(x)] {
                worst = worst.max(to.dot(n).abs());
                rows.push(n);
                rhs.push(to.dot(n));
            }
        }
        for (i, surface) in surfaces.iter().enumerate().filter(|(i, _)| !done[*i]) {
            let (d, n) = match surface.free() {
                Some(s) => {
                    let foot = s.foot(q, Some(near[i]));
                    near[i] = (foot.u, foot.v);
                    s.off(q, &foot)
                }
                None => (surface.dist(q), surface.normal(q)),
            };
            worst = worst.max(d.abs());
            rows.push(n);
            rhs.push(-d);
        }
        // Where rounding is all that is left it gets no better.
        if worst < 1e-13 || worst < 1e-11 && worst >= last {
            break;
        }
        last = worst;
        let step = least_step(&rows, &rhs);
        if step.len() < 1e-15 {
            break;
        }
        q += step;
    }
    if q.dist(p).is_finite() { q } else { p }
}

/// A plane as a facet carries it: unit normal and offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flat {
    pub n: V3,
    pub d: f64,
}

impl Flat {
    pub fn through(o: V3, n: V3) -> Flat {
        let n = n.unit();
        Flat { n, d: n.dot(o) }
    }

    pub fn dist(&self, p: V3) -> f64 {
        self.n.dot(p) - self.d
    }

    /// Whether the two are in one plane and look the same way.
    pub fn is_level(&self, other: &Flat) -> bool {
        self.n.dot(other.n) > 1.0 - 1e-9 && (self.d - other.d).abs() < WELD
    }

    pub fn flipped(&self) -> Flat {
        Flat { n: -self.n, d: -self.d }
    }

    /// Two axes of the plane: `x × y` is its normal.
    pub fn axes(&self) -> (V3, V3) {
        let x = self.n.any_perpendicular();
        (x, self.n.cross(x))
    }

    pub fn point(&self, axes: (V3, V3), p: V2) -> V3 {
        axes.0 * p.x + axes.1 * p.y + self.n * self.d
    }
}

pub fn flatten(axes: (V3, V3), p: V3) -> V2 {
    v2(axes.0.dot(p), axes.1.dot(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Surface> {
        let axis = v3(0.2, -0.4, 1.0).unit();
        let o = v3(1.0, 2.0, -1.0);
        vec![
            Plane { o, n: axis },
            Cylinder { o, axis, r: 1.5 },
            Cone { o, axis, half: 0.5 },
            Sphere { o, r: 2.0 },
            Torus { o, axis, major: 3.0, minor: 0.7 },
            EllipticalCylinder { o, axis, major: axis.any_perpendicular() * 2.0, minor: 0.5 },
        ]
    }

    #[test]
    fn a_projected_point_is_on_the_surface() {
        for s in all() {
            let q = s.project(v3(2.6, 3.1, 1.7));
            assert!(s.dist(q).abs() < 1e-12, "{s:?}");
        }
    }

    #[test]
    fn charts_round_trip_and_keep_their_orientation() {
        for s in all() {
            let p = s.project(v3(2.6, 3.1, 1.7));
            let chart = s.chart(p);
            let (u, v) = chart.uv(p);
            let u = u.unwrap();
            assert!(chart.at(u, v).0.dist(p) < 1e-12, "{s:?}");
            let e = 1e-5;
            let du = (chart.at(u + e, v).0 - chart.at(u - e, v).0) * (0.5 / e);
            let dv = (chart.at(u, v + e).0 - chart.at(u, v - e).0) * (0.5 / e);
            let cross = du.cross(dv);
            assert!((cross.len() - chart.at(u, v).1).abs() < 1e-7, "{s:?}");
            assert!(cross.unit().dist(s.normal(p)) < 1e-7, "{s:?}");
        }
    }

    #[test]
    fn offsets_are_as_far_as_they_say() {
        for s in all().into_iter().filter(|s| !matches!(s, EllipticalCylinder { .. })) {
            let q = s.offset(0.2).unwrap().project(v3(2.6, 3.1, 1.7));
            assert!((s.dist(q) - 0.2).abs() < 1e-10, "{s:?}");
        }
    }

    #[test]
    fn no_point_of_an_ellipse_is_nearer() {
        for (long, minor) in [(2.0, 0.5), (3.0, 2.999), (5.0, 0.01), (1.0, 1.0)] {
            let s = EllipticalCylinder { o: V3::ZERO, axis: V3::Z, major: V3::X * long, minor };
            for k in 0..400 {
                let at = |n: i32, wide: f64| f64::from(k * n % 41 - 20) / 20.0 * wide;
                let p = v3(at(7, 1.3 * long), at(11, 1.5 * minor), 1.0);
                let (d, q) = (s.dist(p), s.project(p));
                let on = (q.x / long).hypot(q.y / minor);
                assert!((on - 1.0).abs() < 1e-12 && (q.dist(p) - d.abs()).abs() < 1e-12, "{long} {minor} {p:?} {q:?}");
                assert_eq!(d > 0.0, (p.x / long).hypot(p.y / minor) > 1.0, "{long} {minor} {p:?}");
                let near = (0..3600).map(|i| f64::from(i).to_radians() / 10.0);
                let least = near.map(|a| v3(long * a.cos(), minor * a.sin(), 1.0).dist(p)).fold(f64::MAX, f64::min);
                assert!(d.abs() < least + 1e-12, "{long} {minor} {p:?}: {d} is not {least}");
            }
        }
    }

    #[test]
    fn a_vertex_settles_on_three_surfaces() {
        let s = [
            Cylinder { o: V3::ZERO, axis: V3::Z, r: 1.0 },
            Plane { o: v3(0.0, 0.0, 2.0), n: V3::Z },
            Plane { o: v3(0.3, 0.0, 0.0), n: V3::X },
        ];
        let q = settle(v3(0.31, 0.94, 1.99), &s.each_ref());
        assert!(q.dist(v3(0.3, (1.0f64 - 0.09).sqrt(), 2.0)) < 1e-12);
    }
}
