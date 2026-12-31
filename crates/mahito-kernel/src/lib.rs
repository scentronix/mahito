//! Mahito's solid modeller.
//!
//! A solid is a closed shell of flat facets in which every facet belongs to a face, and every
//! face knows the exact surface it lies on (a plane, cylinder, elliptical cylinder, cone, sphere or
//! torus, or a free-form one). Booleans work on the facets, where the topology is simple enough to
//! get right; everything that is measured, reported or exported is computed from the surfaces.

pub mod along;
pub mod arrange;
pub mod between;
pub mod blend;
pub mod boolean;
pub mod brep;
pub mod build;
pub mod clearance;
pub mod curves;
pub mod fitted;
mod graze;
pub mod keep;
pub mod loft;
pub mod math;
pub mod nurbs;
pub mod opening;
pub mod overlap;
pub mod sew;
pub mod shell;
pub mod solid;
pub mod surface;
pub mod sweep;
mod taper;
mod tree;
pub mod upto;
pub mod wall;

pub use between::between;
pub use blend::{Blend, Blending, blend, tangent_chain};
pub use boolean::{Op, United, combine};
pub use brep::{Brep, BrepFace, Edge, EdgeCurve};
pub use build::{Curve, Ends, Loop, Profile, Registry, Run, Ways, goes_on, prism, revolve};
pub use clearance::{Extent, Nearest, Shape, nearest};
pub use fitted::{Fitted, Pull};
pub use keep::Keep;
pub use loft::{Leave, Section, loft};
pub use math::{Frame, V2, V3, v2, v3};
pub use nurbs::{Nurbs, NurbsCurve};
pub use opening::{Slab, opening};
pub use overlap::{Overlap, overlap};
pub use sew::{Cap, Patch, sew};
pub use shell::{resize, shell};
pub use solid::{Bounds, Face, Facet, KernelError, Label, Result, Solid, UNKNOWN};
pub use surface::{Flat, Surface};
pub use sweep::{Leg, Path, sweep};
pub use upto::{Stop, Upto, upto};

#[cfg(test)]
mod drawn_tests;
#[cfg(test)]
mod free_tests;
#[cfg(test)]
mod tests;
