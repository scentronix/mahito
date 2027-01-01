//! Mahito's solid modeller.
//!
//! A solid is a closed shell of flat facets in which every facet belongs to a face, and every
//! face knows the exact surface it lies on (a plane, cylinder, cone, sphere or torus). Booleans
//! work on the facets, where the topology is simple enough to get right; everything that is
//! measured, reported or exported is computed from the surfaces.
//!
//! A body of surfaces is one that may end. Where it does, it knows at what: see [`Rims`].

pub mod arrange;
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
pub mod open;
pub mod overlap;
pub mod sew;
pub mod shell;
pub mod solid;
pub mod surface;
pub mod surfacing;
pub mod sweep;
mod tree;

pub use blend::{Blend, Blending, blend, tangent_chain};
pub use boolean::{Op, Parted, United, combine};
pub use brep::{Brep, BrepFace, Edge, EdgeCurve, Rim};
pub use build::{Curve, Ends, Loop, Profile, Registry, Ways, goes_on, prism, revolve};
pub use clearance::{Extent, Nearest, Shape, nearest};
pub use fitted::{Fitted, Pull};
pub use keep::Keep;
pub use loft::{Leave, Section, loft};
pub use math::{Frame, V2, V3, v2, v3};
pub use nurbs::{Nurbs, NurbsCurve};
pub use open::{Chain, spin, strip};
pub use overlap::{Overlap, overlap};
pub use sew::{Cap, Patch, sew};
pub use shell::{resize, shell};
pub use solid::{Bounds, Face, Facet, KernelError, Label, Result, Rims, Solid};
pub use surface::Surface;
pub use surfacing::{Going, extended, flat, left_of};
pub use sweep::{Leg, Path, sweep};

#[cfg(test)]
mod free_tests;
#[cfg(test)]
mod tests;
