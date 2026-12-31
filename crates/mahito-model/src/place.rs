//! Where a sketch on a face lies. Fusion settles that when the sketch is made. When the face changes later,
//! the sketch goes with it as little as it can, so it depends on where it was before, and a document
//! has to hold it.

use std::f64::consts::PI;

use mahito_kernel::{Bounds, Brep, EdgeCurve, Frame, V3, v3};
use serde::{Deserialize, Serialize};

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

    /// Where a sketch that lay here lies now that its face is this one. None if that turned nearly right over.
    pub fn followed(&self, brep: &Brep, f: usize) -> Option<Axes> {
        let was = self.frame();
        let (n, x) = laid(brep, f);
        if was.z.cross(n).len() < TURNED {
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
        points.extend(edge.points.iter().map(|p| seen.local(*p)));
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
