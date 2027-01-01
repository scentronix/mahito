//! Vectors, rigid transforms and frames. Lengths are centimetres and angles radians throughout
//! the kernel, as in Fusion's API.

use std::ops::{Add, AddAssign, Mul, Neg, Sub};

/// Two points closer than this are one point.
pub const WELD: f64 = 1e-6;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v3(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);
    pub const X: V3 = v3(1.0, 0.0, 0.0);
    pub const Y: V3 = v3(0.0, 1.0, 0.0);
    pub const Z: V3 = v3(0.0, 0.0, 1.0);

    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: V3) -> V3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn dist(self, o: V3) -> f64 {
        (self - o).len()
    }

    /// The unit vector, or zero for a vector too short to have a direction.
    pub fn unit(self) -> V3 {
        let len = self.len();
        if len < 1e-300 { V3::ZERO } else { self * (1.0 / len) }
    }

    pub fn lerp(self, o: V3, t: f64) -> V3 {
        self + (o - self) * t
    }

    pub fn array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    pub fn min(self, o: V3) -> V3 {
        v3(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }

    pub fn max(self, o: V3) -> V3 {
        v3(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }

    /// A unit vector at right angles to this one, chosen by a fixed rule: the world axis that is
    /// furthest from it (X before Y before Z), made perpendicular.
    pub fn any_perpendicular(self) -> V3 {
        let d = self.unit();
        let (ax, ay, az) = (d.x.abs(), d.y.abs(), d.z.abs());
        let axis = if ax <= ay + 1e-9 && ax <= az + 1e-9 {
            V3::X
        } else if ay <= az + 1e-9 {
            V3::Y
        } else {
            V3::Z
        };
        (axis - d * d.dot(axis)).unit()
    }
}

impl From<[f64; 3]> for V3 {
    fn from(a: [f64; 3]) -> V3 {
        v3(a[0], a[1], a[2])
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for V3 {
    fn add_assign(&mut self, o: V3) {
        *self = *self + o;
    }
}

impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, k: f64) -> V3 {
        v3(self.x * k, self.y * k, self.z * k)
    }
}

impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

pub const fn v2(x: f64, y: f64) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }

    /// The z part of the cross product: positive when `o` is to the left of `self`.
    pub fn cross(self, o: V2) -> f64 {
        self.x * o.y - self.y * o.x
    }

    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn dist(self, o: V2) -> f64 {
        (self - o).len()
    }

    pub fn unit(self) -> V2 {
        let len = self.len();
        if len < 1e-300 { v2(0.0, 0.0) } else { self * (1.0 / len) }
    }

    /// Turned a quarter turn to the left.
    pub fn left(self) -> V2 {
        v2(-self.y, self.x)
    }

    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}

impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f64> for V2 {
    type Output = V2;
    fn mul(self, k: f64) -> V2 {
        v2(self.x * k, self.y * k)
    }
}

impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        v2(-self.x, -self.y)
    }
}

/// An origin and three perpendicular unit axes: a sketch plane, a joint's frame, or, read as the
/// map from its own coordinates to the world's, a rigid transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub o: V3,
    pub x: V3,
    pub y: V3,
    pub z: V3,
}

impl Default for Frame {
    fn default() -> Frame {
        Frame::WORLD
    }
}

impl Frame {
    pub const WORLD: Frame = Frame { o: V3::ZERO, x: V3::X, y: V3::Y, z: V3::Z };

    /// A frame from its origin, normal and x axis (made perpendicular to the normal).
    pub fn new(o: V3, z: V3, x: V3) -> Frame {
        let z = z.unit();
        let x = (x - z * z.dot(x)).unit();
        Frame { o, x, y: z.cross(x), z }
    }

    pub fn from_normal(o: V3, z: V3) -> Frame {
        Frame::new(o, z, z.any_perpendicular())
    }

    pub fn translation(t: V3) -> Frame {
        Frame { o: t, ..Frame::WORLD }
    }

    /// A turn by `angle` about the line through `o` along `axis`.
    pub fn rotation(o: V3, axis: V3, angle: f64) -> Frame {
        let turn = |v: V3| {
            let k = axis.unit();
            let (s, c) = angle.sin_cos();
            v * c + k.cross(v) * s + k * (k.dot(v) * (1.0 - c))
        };
        Frame { o: o - turn(o), x: turn(V3::X), y: turn(V3::Y), z: turn(V3::Z) }
    }

    /// The reflection in the plane through `o` with normal `n`. Not a rigid motion: its axes are
    /// left-handed, which `is_mirrored` tells.
    pub fn mirror(o: V3, n: V3) -> Frame {
        let n = n.unit();
        let flip = |v: V3| v - n * (2.0 * n.dot(v));
        Frame { o: o - flip(o), x: flip(V3::X), y: flip(V3::Y), z: flip(V3::Z) }
    }

    pub fn is_mirrored(&self) -> bool {
        self.x.cross(self.y).dot(self.z) < 0.0
    }

    /// From the frame's coordinates to the world's.
    pub fn point(&self, p: V3) -> V3 {
        self.o + self.dir(p)
    }

    pub fn dir(&self, d: V3) -> V3 {
        self.x * d.x + self.y * d.y + self.z * d.z
    }

    /// From the world's coordinates to the frame's.
    pub fn local(&self, p: V3) -> V3 {
        self.local_dir(p - self.o)
    }

    pub fn local_dir(&self, d: V3) -> V3 {
        v3(self.x.dot(d), self.y.dot(d), self.z.dot(d))
    }

    /// A point of the frame's xy plane.
    pub fn at(&self, p: V2) -> V3 {
        self.o + self.x * p.x + self.y * p.y
    }

    pub fn flat(&self, p: V3) -> V2 {
        let d = p - self.o;
        v2(self.x.dot(d), self.y.dot(d))
    }

    /// `self` after `inner`: maps a point through `inner` first.
    pub fn then(&self, inner: &Frame) -> Frame {
        Frame { o: self.point(inner.o), x: self.dir(inner.x), y: self.dir(inner.y), z: self.dir(inner.z) }
    }

    pub fn inverse(&self) -> Frame {
        Frame {
            o: -self.local_dir(self.o),
            x: v3(self.x.x, self.y.x, self.z.x),
            y: v3(self.x.y, self.y.y, self.z.y),
            z: v3(self.x.z, self.y.z, self.z.z),
        }
    }

    /// Row by row, the last column the translation: the order of Fusion's `Matrix3D.asArray`.
    pub fn matrix(&self) -> [f64; 16] {
        [
            self.x.x, self.y.x, self.z.x, self.o.x, self.x.y, self.y.y, self.z.y, self.o.y, self.x.z, self.y.z,
            self.z.z, self.o.z, 0.0, 0.0, 0.0, 1.0,
        ]
    }

    pub fn from_matrix(m: &[f64; 16]) -> Frame {
        Frame { o: v3(m[3], m[7], m[11]), x: v3(m[0], m[4], m[8]), y: v3(m[1], m[5], m[9]), z: v3(m[2], m[6], m[10]) }
    }

    pub fn near(&self, other: &Frame, tolerance: f64) -> bool {
        self.matrix().iter().zip(other.matrix()).all(|(a, b)| (a - b).abs() < tolerance)
    }
}

/// How far a point is from the line between two.
pub(crate) fn off_segment(p: V3, a: V3, b: V3) -> f64 {
    let d = b - a;
    p.dist(a.lerp(b, ((p - a).dot(d) / d.dot(d).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0)))
}

/// Solves `rows · x = rhs` for the smallest `x`, dropping directions the rows barely determine:
/// two surfaces that touch give one equation, not two that contradict each other.
pub fn least_step(rows: &[V3], rhs: &[f64]) -> V3 {
    // Gram-Schmidt over the rows, carrying the right-hand sides along.
    let (mut basis, mut found) = ([(V3::ZERO, 0.0); 3], 0);
    for (row, value) in rows.iter().zip(rhs) {
        let (mut r, mut v) = (*row, *value);
        for (b, bv) in &basis[..found] {
            let k = b.dot(r);
            r = r - *b * k;
            v -= bv * k;
        }
        let len = r.len();
        if len > 1e-5 && found < 3 {
            basis[found] = (r * (1.0 / len), v / len);
            found += 1;
        }
    }
    basis[..found].iter().fold(V3::ZERO, |sum, (b, v)| sum + *b * *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_invert_and_compose() {
        let f = Frame::rotation(v3(1.0, 2.0, 3.0), v3(1.0, 1.0, 0.3), 0.7);
        let p = v3(0.4, -2.0, 5.0);
        assert!(f.inverse().point(f.point(p)).dist(p) < 1e-12);
        assert!(f.then(&f.inverse()).near(&Frame::WORLD, 1e-12));
        assert!(Frame::from_matrix(&f.matrix()).near(&f, 0.0 + 1e-15));
        assert!(Frame::mirror(v3(1.0, 0.0, 0.0), V3::X).point(V3::ZERO).dist(v3(2.0, 0.0, 0.0)) < 1e-12);
    }

    #[test]
    fn a_least_step_ignores_repeated_equations() {
        let step = least_step(&[V3::X, V3::X, V3::Y], &[0.5, 0.5, -1.0]);
        assert!(step.dist(v3(0.5, -1.0, 0.0)) < 1e-12);
    }
}
