//! Features that take bodies as a whole: to move, copy, remove, split and scale them.

use serde::{Deserialize, Serialize};

use crate::datum::PointRef;
use crate::doc::{AxisRef, FaceRef, PlaneRef, Quantity};

/// The bodies are in the order of their component, as in Fusion, but those to copy are in the order they were given in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "does", rename_all = "lowercase")]
pub enum Whole {
    Move {
        bodies: Vec<String>,
        by: Moving,
    },
    Copy {
        bodies: Vec<String>,
    },
    Remove {
        body: String,
    },
    /// The piece behind the cutter stays the body it was, and the one in front of it is a new one.
    Split {
        bodies: Vec<String>,
        by: Cutter,
    },
    /// The body stays whole, and only these faces of it are divided.
    Divide {
        faces: Vec<FaceRef>,
        by: Cutter,
    },
    /// The same in all directions.
    Scale {
        bodies: Vec<String>,
        about: PointRef,
        factor: Quantity,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Moving {
    /// By a matrix in the component, a row after the other.
    Free([f64; 16]),
    /// Along the axes of the component.
    Steps {
        x: Quantity,
        y: Quantity,
        z: Quantity,
    },
    Along {
        line: AxisRef,
        distance: Quantity,
    },
    /// By the right hand.
    Turn {
        axis: AxisRef,
        angle: Quantity,
    },
    /// By as much as it is from one point to the other.
    Onto {
        from: PointRef,
        to: PointRef,
    },
    /// For the point to come to lie here in the component.
    Place {
        point: PointRef,
        x: Quantity,
        y: Quantity,
        z: Quantity,
    },
}

/// What divides a body or a face. It goes on without an end, and its front is where its normal points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cutter {
    /// A flat face looks out of its body.
    Plane(PlaneRef),
    /// A line of a sketch, square to that, which has its front on the right. Or a circle, with that outside.
    Curve([String; 2]),
    /// The outside of a cylinder.
    Round(FaceRef),
}

impl Whole {
    /// The word Fusion begins its name with.
    pub fn word(&self) -> &'static str {
        match self {
            Whole::Move { .. } => "Move",
            Whole::Copy { .. } => "CopyPasteBodies",
            Whole::Remove { .. } => "RemoveBody",
            Whole::Split { .. } => "Split",
            Whole::Divide { .. } => "SplitFace",
            Whole::Scale { .. } => "Scale",
        }
    }

    /// The bodies it names.
    pub fn bodies(&self) -> &[String] {
        match self {
            Whole::Move { bodies, .. }
            | Whole::Copy { bodies }
            | Whole::Split { bodies, .. }
            | Whole::Scale { bodies, .. } => bodies,
            Whole::Remove { body } => std::slice::from_ref(body),
            Whole::Divide { .. } => &[],
        }
    }

    pub(crate) fn bodies_mut(&mut self) -> &mut [String] {
        match self {
            Whole::Move { bodies, .. }
            | Whole::Copy { bodies }
            | Whole::Split { bodies, .. }
            | Whole::Scale { bodies, .. } => bodies,
            Whole::Remove { body } => std::slice::from_mut(body),
            Whole::Divide { .. } => &mut [],
        }
    }
}
