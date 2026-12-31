//! Where a sketch on a face or a construction plane lies. Fusion settles that when the sketch is made. When
//! the face or the plane changes later, the sketch goes with it as little as it can, so it depends on where
//! it was before, and a document has to hold it.

use std::f64::consts::PI;

use mahito_kernel::{Bounds, Brep, EdgeCurve, Frame, V3, v3};
use serde::{Deserialize, Serialize};

use crate::doc::Base;

/// The origin and the axes of a sketch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Axes {
    pub o: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
}

/// Fusion takes a face that turned by less than this for one that did not.
const TURNED: f64 = 1e-6;

/// The cosine of 160 degrees. Of the turns of a face measured in Fusion all up to 120 degrees follow the rule
/// below, and two at 167 and 170 did not: which way round a sketch is then depends on the steps it took there.
const OVER: f64 = -0.939_692_620_785_908_4;

impl Axes {
    pub fn of(frame: &Frame) -> Axes {
        let tidy = |v: V3| v.array().map(|n| n + 0.0); // not -0, which a file does not keep
        Axes { o: tidy(frame.o), x: tidy(frame.x), y: tidy(frame.y) }
    }

    pub fn frame(&self) -> Frame {
        let (x, y) = (V3::from(self.x), V3::from(self.y));
        Frame { o: self.o.into(), x, y, z: x.cross(y) }
    }

    /// Of a new sketch on a flat face: the origin is the component's, dropped onto it.
    pub fn new(brep: &Brep, f: usize) -> Axes {
        let (n, x) = laid(brep, f);
        Axes::of(&Frame { o: n * n.dot(brep.faces[f].inside), x, y: n.cross(x), z: n })
    }

    /// Whether a face only slid since a sketch lay on it here.
    pub fn is_along(&self, brep: &Brep, f: usize) -> bool {
        self.frame().z.cross(laid(brep, f).0).len() < TURNED
    }

    /// Where a sketch that lay here lies now that its face is this one. None if that turned nearly right over.
    pub fn followed(&self, brep: &Brep, f: usize) -> Option<Axes> {
        let was = self.frame();
        let (n, x) = laid(brep, f);
        if self.is_along(brep, f) {
            // It keeps its x and only slides. On a face that looks the other way now, y turns over.
            let y = if was.z.dot(n) < 0.0 { -was.y } else { was.y };
            let far = was.z.dot(brep.faces[f].inside - was.o);
            let o = if far.abs() < 1e-9 { was.o } else { was.o + was.z * far };
            return Some(Axes::of(&Frame { o, x: was.x, y, z: n }));
        }
        // If y stays as it was it is known, however far the face turned.
        if was.z.dot(n) < OVER && was.y.dot(n).abs() > TURNED {
            return None;
        }
        // The axes of a new one, turned half round if that is nearer to those it had, in the middle.
        let x = if was.y.cross(n).dot(x) < -TURNED { -x } else { x };
        Some(Axes::of(&Frame { o: middle(brep, f), x, y: n.cross(x), z: n }))
    }

    /// Of a new sketch on a construction plane, which is given with its own first axis as x. That only
    /// counts on a slant, or across a curve: on others that look along an axis of the component, y is the
    /// component's.
    pub fn on_plane(plane: &Frame, base: Base) -> Axes {
        let n = plane.z;
        let along = |axis: V3| n.cross(axis).len() < TURNED;
        let x = if base == Base::Across {
            plane.x
        } else if along(V3::Z) || along(V3::X) {
            V3::Y.cross(n).unit()
        } else if along(V3::Y) {
            n.cross(V3::Z).unit()
        } else {
            plane.x
        };
        let o = if base == Base::Across { plane.o } else { n * n.dot(plane.o) };
        Axes::of(&Frame { o, x, y: n.cross(x), z: n })
    }

    /// Where a sketch that lay here lies now that its construction plane is this one. The origin is the
    /// component's again, and y stays as near as it can to what it was.
    pub fn along_plane(&self, plane: &Frame) -> Axes {
        let (was, n) = (self.frame(), plane.z);
        let o = n * n.dot(plane.o);
        if was.z.dist(n) < 1e-9 {
            return Axes { o: Axes::of(&Frame { o, ..was }).o, ..*self };
        }
        let x = was.y.cross(n);
        let x = if x.len() < TURNED { -was.x } else { x.unit() };
        Axes::of(&Frame { o, x, y: n.cross(x), z: n })
    }
}

/// A flat face as the plane it lies in, with the x axis of a new sketch on it.
pub fn plane_of(brep: &Brep, f: usize) -> Frame {
    Axes::new(brep, f).frame()
}

/// The normal of a flat face, and the x axis of a new sketch on it.
fn laid(brep: &Brep, f: usize) -> (V3, V3) {
    let n = brep.normal(f, brep.faces[f].inside);
    (n, brep.solid.faces[brep.faces[f].source as usize].sketch_y(n).cross(n).unit())
}

/// The middle of a flat face, as Fusion has it: of the box round it in the axes of a sketch on it.
pub fn middle(brep: &Brep, f: usize) -> V3 {
    let (n, x) = laid(brep, f);
    let seen = Frame { o: brep.faces[f].inside, x, y: n.cross(x), z: n };
    seen.point(spread(brep, f, &seen).centre())
}

/// What a face takes up, seen in a frame.
fn spread(brep: &Brep, f: usize, seen: &Frame) -> Bounds {
    let mut points = Vec::new();
    for (e, _) in brep.faces[f].loops.iter().flatten() {
        let edge = &brep.edges[*e as usize];
        let furthest = brep.furthest(*e as usize, &[seen.x, seen.y]);
        points.extend(edge.points.iter().chain(&furthest).map(|p| seen.local(*p)));
        let (own, [a, b], start, sweep) = match &edge.curve {
            EdgeCurve::Circle { frame, r, start, sweep } => (frame, [*r, *r], start, sweep),
            EdgeCurve::Ellipse { frame, major, minor, start, sweep } => (frame, [*major, *minor], start, sweep),
            _ => continue,
        };
        // A round edge can reach further than the points it is known at.
        for axis in [seen.x, seen.y] {
            let top = (b * own.y.dot(axis)).atan2(a * own.x.dot(axis));
            let on = [top, top + PI].into_iter().filter(|t| (t - start).rem_euclid(2.0 * PI) <= *sweep);
            points.extend(on.map(|t| seen.local(own.point(v3(a * t.cos(), b * t.sin(), 0.0)))));
        }
    }
    Bounds::of(points.into_iter())
}

#[cfg(test)]
mod tests {
    use mahito_kernel::surface::Flat;
    use mahito_kernel::{
        Cap, Curve, Ends, Nurbs, NurbsCurve, Op, Patch, Profile, Registry, Ways, combine, prism, sew, v2,
    };

    use super::*;

    /// A bar along y with a parabola for its top, which is highest between the points its edges are known at,
    /// and what is left of it when a block takes the end off.
    #[test]
    fn a_sketch_on_a_flat_face_with_free_form_edges() {
        let (left, right, high) = (-2.0, 2.0, 16.0 / 7.0);
        let row = |y: f64| {
            let corners = [v3(right, y, 0.0), v3(left, y, 0.0), v3(left, y, 1.0)];
            let top = NurbsCurve {
                degree: 2,
                knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                points: vec![corners[2], v3(0.5, y, 4.0), corners[0]],
                weights: vec![1.0; 3],
            };
            vec![NurbsCurve::line(corners[0], corners[1]), NurbsCurve::line(corners[1], corners[2]), top]
        };
        let rows = [row(0.0), row(3.0)];
        let side = |i: usize| {
            let surface = Nurbs::over(&rows.each_ref().map(|r| r[i].clone()), 1, vec![0.0, 0.0, 1.0, 1.0]).unwrap();
            Patch { surface: surface.into(), label: "side".into() }
        };
        let cap =
            |y: f64, rank: i32, up: V3| Cap { plane: Flat::through(V3::Y * y, V3::Y), label: "cap".into(), rank, up };
        let mut registry = Registry::default();
        // The sketch of the first end has its y down. The other end is in the plane of none.
        let bar = sew(&mut registry, &[0, 1, 2].map(side), &[cap(0.0, -1, -V3::Z), cap(3.0, 1, V3::ZERO)]).unwrap();
        let square = [(-5.0, -5.0), (5.0, -5.0), (5.0, 5.0), (-5.0, 5.0)].map(|(x, y)| v2(x, y));
        let round = (0..4).map(|i| (Curve::Line { a: square[i], b: square[(i + 1) % 4] }, "cut".into())).collect();
        let ends = Ends { start: "s".into(), end: "e".into(), ranks: [-1, 1], ways: Ways::RANKS, up: V3::X };
        let plane = Frame::new(v3(0.0, 2.0, 0.0), V3::Y, V3::Z);
        let block = prism(&mut registry, &plane, &Profile::new(vec![round]), 0.0, 5.0, 0.0, &ends).unwrap();
        let cut = combine(&bar, &block, Op::Difference).unwrap();
        for (solid, y, n, up) in [
            (&bar, 0.0, -V3::Y, -V3::Z),
            (&bar, 3.0, V3::Y, V3::X),
            (&cut, 0.0, -V3::Y, -V3::Z),
            (&cut, 2.0, V3::Y, V3::X),
        ] {
            let brep = Brep::of(solid);
            let on = |f: &usize| brep.surface(*f).is_plane() && brep.normal(*f, brep.faces[*f].inside).dist(n) < 1e-9;
            let f = (0..brep.faces.len()).find(on).unwrap();
            let axes = Axes::new(&brep, f).frame();
            assert!(axes.y.dist(up) < 1e-9 && axes.z.dist(n) < 1e-9 && axes.o.dist(V3::Y * y) < 1e-9, "{axes:?}");
            let middle = middle(&brep, f);
            assert!(middle.dist(v3(0.0, y, high * 0.5)) < 1e-8, "{middle:?}");
        }
    }
}
