//! Solids as bytes, to be kept in a file and read back exactly: every number bit for bit, every
//! list in its order. The exact boundary ([`Brep`](crate::Brep)) is not in it, because it follows from
//! the solid.
//!
//! `keep!` makes the writing and the reading of a type from one list of what is in it. A field or a
//! kind of surface that the list lacks does not compile.

use std::sync::Arc;

use crate::boolean::Op;
use crate::build::{Curve, Ends, Profile, Ways};
use crate::curves::{Drawn, Oval, Stretch};
use crate::freeform::{FreeForm, Shape};
use crate::math::{Frame, V2, V3};
use crate::nurbs::{Nurbs, NurbsCurve};
use crate::sew::{Cap, Patch};
use crate::solid::{Back, Face, Facet, Solid};
use crate::surface::{Flat, Surface};
use crate::sweep::{Leg, Path, Twist};

pub trait Keep: Sized {
    fn put(&self, out: &mut Vec<u8>);

    /// Reads one from the front of `from`. None if that is not what is there.
    fn take(from: &mut &[u8]) -> Option<Self>;

    /// Whether the two are the same to the last bit. By `==` 0.0 is -0.0, and an angle can be half a
    /// turn off between them.
    fn is_exactly(&self, other: &Self) -> bool;
}

#[macro_export]
macro_rules! keep {
    (struct $name:ident { $($field:ident),* $(,)? }) => {
        impl $crate::keep::Keep for $name {
            fn put(&self, out: &mut Vec<u8>) {
                let $name { $($field),* } = self;
                $($field.put(out);)*
            }
            fn take(from: &mut &[u8]) -> Option<Self> {
                $(let $field = $crate::keep::Keep::take(from)?;)*
                Some($name { $($field),* })
            }
            fn is_exactly(&self, other: &Self) -> bool {
                $(self.$field.is_exactly(&other.$field))&&*
            }
        }
    };
    // Each kind with the number it has in the file.
    (enum $name:ident { $($number:literal $kind:ident $({ $($field:ident),* $(,)? })? $(($it:ident))?),* $(,)? }) => {
        impl $crate::keep::Keep for $name {
            fn put(&self, out: &mut Vec<u8>) {
                match self {
                    $($name::$kind $({ $($field),* })? $(($it))? => {
                        out.push($number);
                        $($($field.put(out);)*)?
                        $($it.put(out);)?
                    })*
                }
            }
            fn take(from: &mut &[u8]) -> Option<Self> {
                let (number, rest) = from.split_first()?;
                *from = rest;
                match number {
                    $($number => {
                        $($(let $field = $crate::keep::Keep::take(from)?;)*)?
                        $(let $it = $crate::keep::Keep::take(from)?;)?
                        Some($name::$kind $({ $($field),* })? $(($it))?)
                    })*
                    _ => None,
                }
            }
            fn is_exactly(&self, other: &Self) -> bool {
                // The kinds first: most that differ do so there.
                std::mem::discriminant(self) == std::mem::discriminant(other) && {
                    let bytes = |it: &Self| { let mut out = Vec::new(); it.put(&mut out); out };
                    bytes(self) == bytes(other)
                }
            }
        }
    };
}

keep!(enum Surface {
    0 Plane { o, n },
    1 Cylinder { o, axis, r },
    2 Cone { o, axis, half },
    3 Sphere { o, r },
    4 Torus { o, axis, major, minor },
    5 Free(surface),
    6 EllipticalCylinder { o, axis, major, minor },
});
keep!(enum Curve { 0 Line { a, b }, 1 Arc { c, r, start, sweep } });
keep!(enum Drawn { 0 Plain(curve), 1 Oval(oval), 2 Spline(curve) });
keep!(struct Oval { c, major, minor, start, sweep });
keep!(struct Stretch { curve, from, to });
keep!(enum Op { 0 Union {}, 1 Difference {}, 2 Intersection {}, 3 Attach {} });
keep!(struct V2 { x, y });
keep!(struct V3 { x, y, z });
keep!(struct Frame { o, x, y, z });
keep!(struct Flat { n, d });
keep!(struct Face { surface, flip, label, rank, run, settled, back, halves, up, part });
keep!(struct Back { start, end, left });
keep!(struct Facet { flat, loops, face, at });
keep!(struct Profile { loops });
keep!(struct Ends { start, end, ranks, ways, up });
keep!(enum Ways { 0 Old {}, 1 Settled(sides) });
keep!(struct Path { pieces, closed });
keep!(struct Twist { angle, joints });
keep!(struct Patch { surface, label });
keep!(struct Cap { plane, label, rank, up });
keep!(enum Leg { 0 Line { a, b }, 1 Arc { c, z, a, sweep } });

impl Keep for NurbsCurve {
    fn put(&self, out: &mut Vec<u8>) {
        let NurbsCurve { degree, knots, points, weights } = self;
        degree.put(out);
        knots.put(out);
        points.put(out);
        weights.put(out);
    }

    fn take(from: &mut &[u8]) -> Option<NurbsCurve> {
        NurbsCurve::new(Keep::take(from)?, Keep::take(from)?, Keep::take(from)?, Keep::take(from)?).ok()
    }

    fn is_exactly(&self, other: &NurbsCurve) -> bool {
        self.degree == other.degree
            && self.knots.is_exactly(&other.knots)
            && self.points.is_exactly(&other.points)
            && self.weights.is_exactly(&other.weights)
    }
}

/// The rest of it is worked out from what makes it.
impl Keep for FreeForm {
    fn put(&self, out: &mut Vec<u8>) {
        match self.shape() {
            Shape::Spline(s) => {
                out.push(0);
                s.put(out);
            }
            Shape::Helical(s) => {
                out.push(1);
                s.frame.put(out);
                s.curve.put(out);
                [s.turn, s.from, s.to].iter().for_each(|n| n.put(out));
            }
        }
    }

    fn take(from: &mut &[u8]) -> Option<FreeForm> {
        let (number, rest) = from.split_first()?;
        *from = rest;
        if *number == 0 {
            return Some(Nurbs::take(from)?.into());
        }
        let (frame, curve) = (Keep::take(from)?, Keep::take(from)?);
        FreeForm::helical(frame, curve, Keep::take(from)?, Keep::take(from)?, Keep::take(from)?).ok()
    }

    fn is_exactly(&self, other: &FreeForm) -> bool {
        let bytes = |s: &FreeForm| {
            let mut out = Vec::new();
            s.put(&mut out);
            out
        };
        bytes(self) == bytes(other)
    }
}

/// The rest of it is worked out from these.
impl Keep for Nurbs {
    fn put(&self, out: &mut Vec<u8>) {
        self.degree().put(out);
        self.knots().iter().for_each(|knots| knots.to_vec().put(out));
        self.points().to_vec().put(out);
        self.weights().to_vec().put(out);
    }

    fn take(from: &mut &[u8]) -> Option<Nurbs> {
        let degree = Keep::take(from).filter(|degree: &[usize; 2]| degree.iter().all(|d| *d <= from.len()))?;
        Nurbs::new(degree, Keep::take(from)?, Keep::take(from)?, Keep::take(from)?).ok()
    }

    fn is_exactly(&self, other: &Nurbs) -> bool {
        let bytes = |s: &Nurbs| {
            let mut out = Vec::new();
            s.put(&mut out);
            out
        };
        bytes(self) == bytes(other)
    }
}

impl Keep for Solid {
    fn put(&self, out: &mut Vec<u8>) {
        let Solid { points, facets, faces } = self;
        points.put(out);
        facets.put(out);
        faces.put(out);
    }

    fn take(from: &mut &[u8]) -> Option<Solid> {
        let solid = Solid { points: Keep::take(from)?, facets: Keep::take(from)?, faces: Keep::take(from)? };
        // Everything that works on solids goes by these without asking.
        let fits = |f: &Facet| {
            let ring = |l: &Vec<u32>| l.len() > 2 && l.iter().all(|&v| (v as usize) < solid.points.len());
            (f.face as usize) < solid.faces.len() && !f.loops.is_empty() && f.loops.iter().all(ring)
        };
        solid.facets.iter().all(fits).then_some(solid)
    }

    fn is_exactly(&self, other: &Solid) -> bool {
        self.points.is_exactly(&other.points)
            && self.facets.is_exactly(&other.facets)
            && self.faces.is_exactly(&other.faces)
    }
}

/// Seven bits to a byte, the lowest first: most numbers are small.
impl Keep for u64 {
    fn put(&self, out: &mut Vec<u8>) {
        let mut n = *self;
        while n > 0x7f {
            out.push(n as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    }

    fn take(from: &mut &[u8]) -> Option<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = from.split_first()?;
            *from = rest;
            n |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }

    fn is_exactly(&self, other: &u64) -> bool {
        self == other
    }
}

/// Those that are written as another type.
macro_rules! keep_as {
    ($($name:ty: |$it:ident| $to:expr, |$was:ident: $as:ty| $back:expr;)*) => {$(
        impl Keep for $name {
            fn put(&self, out: &mut Vec<u8>) {
                let $it = self;
                $to.put(out);
            }
            fn take(from: &mut &[u8]) -> Option<Self> {
                let $was = <$as>::take(from)?;
                $back
            }
            fn is_exactly(&self, other: &Self) -> bool {
                self == other
            }
        }
    )*};
}

keep_as! {
    u32: |n| u64::from(*n), |n: u64| u32::try_from(n).ok();
    usize: |n| *n as u64, |n: u64| usize::try_from(n).ok();
    // The sign goes last, so that small ones below zero are short too.
    i32: |n| u64::from((n << 1 ^ n >> 31) as u32), |n: u32| Some((n >> 1) as i32 ^ -((n & 1) as i32));
    bool: |b| u64::from(*b), |n: u64| (n < 2).then_some(n == 1);
}

impl Keep for f64 {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_bits().to_le_bytes());
    }

    fn take(from: &mut &[u8]) -> Option<f64> {
        let (bytes, rest) = from.split_first_chunk()?;
        *from = rest;
        Some(f64::from_bits(u64::from_le_bytes(*bytes)))
    }

    fn is_exactly(&self, other: &f64) -> bool {
        self.to_bits() == other.to_bits()
    }
}

impl<T: Keep> Keep for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.len().put(out);
        self.iter().for_each(|item| item.put(out));
    }

    fn take(from: &mut &[u8]) -> Option<Vec<T>> {
        // Nothing takes less than a byte, so a longer list than that is none.
        let count = usize::take(from).filter(|count| *count <= from.len())?;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(T::take(from)?);
        }
        Some(out)
    }

    fn is_exactly(&self, other: &Vec<T>) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(a, b)| a.is_exactly(b))
    }
}

impl<T: Keep> Keep for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        self.iter().for_each(|it| it.put(out));
    }

    fn take(from: &mut &[u8]) -> Option<Option<T>> {
        if bool::take(from)? { T::take(from).map(Some) } else { Some(None) }
    }

    fn is_exactly(&self, other: &Option<T>) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.is_exactly(b),
            (a, b) => a.is_none() && b.is_none(),
        }
    }
}

impl<T: Keep, const N: usize> Keep for [T; N] {
    fn put(&self, out: &mut Vec<u8>) {
        self.iter().for_each(|item| item.put(out));
    }

    fn take(from: &mut &[u8]) -> Option<[T; N]> {
        let mut out = Vec::with_capacity(N);
        for _ in 0..N {
            out.push(T::take(from)?);
        }
        out.try_into().ok()
    }

    fn is_exactly(&self, other: &[T; N]) -> bool {
        self.iter().zip(other).all(|(a, b)| a.is_exactly(b))
    }
}

impl<A: Keep, B: Keep> Keep for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }

    fn take(from: &mut &[u8]) -> Option<(A, B)> {
        Some((A::take(from)?, B::take(from)?))
    }

    fn is_exactly(&self, other: &(A, B)) -> bool {
        self.0.is_exactly(&other.0) && self.1.is_exactly(&other.1)
    }
}

impl Keep for String {
    fn put(&self, out: &mut Vec<u8>) {
        self.len().put(out);
        out.extend_from_slice(self.as_bytes());
    }

    fn take(from: &mut &[u8]) -> Option<String> {
        let count = usize::take(from)?;
        let (text, rest) = from.split_at_checked(count)?;
        *from = rest;
        String::from_utf8(text.to_vec()).ok()
    }

    fn is_exactly(&self, other: &String) -> bool {
        self == other
    }
}

keep_as! {
    Arc<str>: |text| text.to_string(), |text: String| Some(text.into());
}

/// What is shared is the same without a look at it.
impl<T: Keep> Keep for Arc<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (**self).put(out);
    }

    fn take(from: &mut &[u8]) -> Option<Arc<T>> {
        T::take(from).map(Arc::new)
    }

    fn is_exactly(&self, other: &Arc<T>) -> bool {
        Arc::ptr_eq(self, other) || (**self).is_exactly(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{v2, v3};
    use crate::{NurbsCurve, Registry, combine, prism, revolve};

    fn bytes(it: &impl Keep) -> Vec<u8> {
        let mut out = Vec::new();
        it.put(&mut out);
        out
    }

    #[test]
    fn everything_comes_back_to_the_last_bit() {
        let (o, axis) = (v3(-0.0, 1.0 / 3.0, 1e-300), v3(0.6, 0.0, -0.8));
        let arcs = [1.0, 1.0 / 3.0].map(|r| NurbsCurve::arc(&Frame::WORLD, r, 0.1, 1.0));
        let bow = Nurbs::over(&arcs, 1, vec![0.0, 0.0, 1.0, 1.0]).unwrap();
        let screw = FreeForm::helical(Frame::WORLD, arcs[0].clone(), 1.0 / 3.0, -0.1, 7.0).unwrap();
        for surface in [
            Surface::Plane { o, n: axis },
            Surface::Cylinder { o, axis, r: 0.1 },
            Surface::Cone { o, axis, half: 0.5 },
            Surface::Sphere { o, r: 2.0 },
            Surface::Torus { o, axis, major: 3.0, minor: 0.7 },
            Surface::Free(bow.into()),
            Surface::Free(screw.into()),
            Surface::EllipticalCylinder { o, axis, major: axis, minor: 0.7 },
        ] {
            let back = Surface::take(&mut &bytes(&surface)[..]).unwrap();
            assert!(back.is_exactly(&surface), "{surface:?} became {back:?}");
        }
        for n in [0, 1, -1, 63, -64, 64, i32::MAX, i32::MIN] {
            assert_eq!(i32::take(&mut &bytes(&n)[..]), Some(n));
        }
        for n in [0, 127, 128, u64::MAX] {
            assert_eq!(u64::take(&mut &bytes(&n)[..]), Some(n));
        }
        assert!(!0.0f64.is_exactly(&-0.0));
    }

    /// A ball with a square hole through it.
    fn drilled() -> Solid {
        let mut registry = Registry::default();
        let ends = Ends { start: "start".into(), end: "end".into(), ranks: [-1, 1], ways: Ways::RANKS, up: V3::ZERO };
        let half = vec![
            (
                Curve::Arc {
                    c: V2::default(),
                    r: 1.0,
                    start: -std::f64::consts::FRAC_PI_2,
                    sweep: std::f64::consts::PI,
                },
                "ball",
            ),
            (Curve::Line { a: v2(0.0, 1.0), b: v2(0.0, -1.0) }, "axis"),
        ];
        let corners = [v2(-0.3, -0.3), v2(0.3, -0.3), v2(0.3, 0.3), v2(-0.3, 0.3)];
        let square = (0..4).map(|i| (Curve::Line { a: corners[i], b: corners[(i + 1) % 4] }, "side"));
        let named = |l: Vec<(Curve, &str)>| Profile::new(vec![l.into_iter().map(|(c, n)| (c, n.into())).collect()]);
        let turn = std::f64::consts::TAU;
        let ball = revolve(&mut registry, &Frame::WORLD, &named(half), 0.0, turn, &ends).unwrap();
        let rod = prism(&mut registry, &Frame::WORLD, &named(square.collect()), -2.0, 2.0, 0.0, &ends).unwrap();
        combine(&ball, &rod, Op::Difference).unwrap()
    }

    #[test]
    fn a_solid_that_is_not_whole_is_none() {
        let solid = drilled();
        let whole = bytes(&solid);
        assert!(Solid::take(&mut &whole[..]).unwrap().is_exactly(&solid));
        for cut in (0..whole.len()).step_by(7) {
            assert!(Solid::take(&mut &whole[..cut]).is_none(), "cut off at {cut}");
        }
        // Damaged it can still read as one, but then as one that nothing goes wrong with.
        for at in (0..whole.len()).step_by(5) {
            let mut damaged = whole.clone();
            damaged[at] ^= 0xff;
            if let Some(solid) = Solid::take(&mut &damaged[..]) {
                let _ = (solid.bounds(), solid.facet_volume());
            }
        }
    }
}
