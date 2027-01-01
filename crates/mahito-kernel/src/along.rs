//! Where one is after going some way along a path, for what is laid out along it.

use crate::math::{V3, WELD};
use crate::sweep::{Leg, Path};

/// Directions that differ less than this are the same.
const SMOOTH: f64 = 1e-6;

/// A point of a path, and the way it goes there.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub at: V3,
    pub heading: V3,
}

impl Path {
    /// The point this far along it, and beyond an end straight on from there. A closed one goes round again. Just at
    /// a corner it still goes the way it came there, but where a closed one begins the way it sets out. Beyond an arc
    /// it goes as that does where it is nearest.
    pub fn spot(&self, along: f64) -> Spot {
        let mut run = along;
        if self.closed {
            run = run.rem_euclid(self.len());
            // Which side of that corner it is on is only rounding.
            if run > self.len() - WELD {
                run = 0.0;
            }
        }
        let last = self.pieces.len() - 1;
        for (i, (piece, _)) in self.pieces.iter().enumerate() {
            let len = piece.len();
            if run > len + WELD && i < last {
                run -= len;
                continue;
            }
            let t = (run / len).clamp(0.0, 1.0);
            let heading = piece.heading(t);
            let at = piece.at(t) + heading * (run - len * t);
            let heading = if let Leg::Arc { c, z, .. } = *piece { z.cross(at - c).unit() } else { heading };
            return Spot { at, heading };
        }
        Spot { at: V3::ZERO, heading: V3::ZERO }
    }

    /// Its points nearest to another one, with how far along it they are: a corner is two of them.
    pub fn nearest(&self, to: V3) -> Vec<(f64, Spot)> {
        let (mut found, mut run) = (Vec::new(), 0.0);
        for (piece, _) in &self.pieces {
            for t in piece.nearest(to) {
                found.push((run + piece.len() * t, Spot { at: piece.at(t), heading: piece.heading(t) }));
            }
            run += piece.len();
        }
        let far = |(_, spot): &(f64, Spot)| spot.at.dist(to);
        let least = found.iter().map(far).fold(f64::INFINITY, f64::min);
        found.retain(|spot| far(spot) < least + WELD);
        found
    }

    /// Whether this far along a closed one is the corner where it begins, after going round.
    pub fn is_round_again(&self, along: f64) -> bool {
        let turns = (along / self.len()).round();
        let comes = self.pieces.last().map_or(V3::ZERO, |(piece, _)| piece.heading(1.0));
        let corner = self.closed && comes.dist(self.sets_off()) > SMOOTH;
        corner && turns != 0.0 && (along - turns * self.len()).abs() < WELD
    }

    /// Whether every point of an arc of it is as near to this one.
    pub fn is_around(&self, p: V3) -> bool {
        self.pieces.iter().any(|(piece, _)| matches!(*piece, Leg::Arc { c, z, .. } if (p - c).cross(z).len() < WELD))
    }

    /// The normal of the plane it is in. None for a straight one and one that is in no plane.
    pub fn normal(&self) -> Option<V3> {
        let mut normal = None;
        let first = self.sets_off();
        for (piece, _) in &self.pieces {
            normal = normal.or(match *piece {
                Leg::Arc { z, .. } => Some(z),
                Leg::Line { .. } => Some(first.cross(piece.heading(0.0))).filter(|n| n.len() > SMOOTH).map(V3::unit),
            });
        }
        let within = |n: &V3| {
            self.pieces.iter().all(|(piece, _)| match *piece {
                Leg::Arc { z, .. } => z.cross(*n).len() < SMOOTH,
                Leg::Line { .. } => piece.heading(0.0).dot(*n).abs() < SMOOTH,
            })
        };
        normal.filter(within)
    }
}

impl Leg {
    /// Where on it the points nearest to another one can be, as fractions of it.
    fn nearest(&self, to: V3) -> Vec<f64> {
        match *self {
            Leg::Line { a, b } => vec![((to - a).dot(b - a) / (b - a).dot(b - a)).clamp(0.0, 1.0)],
            Leg::Arc { c, z, a, sweep } => {
                let (x, out) = ((a - c).unit(), to - c);
                let (x, y) = (x.dot(out), z.cross(x).dot(out));
                // From its axis all of it is as near, and that counts as where it begins.
                let turn = if x.hypot(y) < WELD { 0.0 } else { y.atan2(x).rem_euclid(std::f64::consts::TAU) };
                [Some(turn / sweep).filter(|t| *t <= 1.0), Some(0.0), Some(1.0)].into_iter().flatten().collect()
            }
        }
    }
}
