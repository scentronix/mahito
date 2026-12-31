//! Construction planes, axes and points, by what they are made from. A plane parallel to another is a
//! [`Plane`](crate::doc::Plane), as it always was.

use serde::{Deserialize, Serialize};

use crate::doc::{Among, AxisRef, FaceRef, PathRef, PlaneRef, Quantity};
use crate::sketch::is_false;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Datum {
    pub by: By,
}

/// One for each way Fusion has. The order of what they name counts: it decides which way they look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    // Planes.
    /// Parallel to a plane, through a point.
    Through {
        plane: PlaneRef,
        point: PointRef,
    },
    /// Turned out of a plane about a line.
    Angle {
        line: AxisRef,
        angle: Quantity,
        plane: PlaneRef,
    },
    /// Turned about the axis of a round face. Fusion takes a plane for it too, but nothing depends on that and
    /// it tells it to nobody.
    About {
        face: FaceRef,
        angle: Quantity,
    },
    /// Half way between two parallel planes, or two that cross.
    Middle {
        one: PlaneRef,
        two: PlaneRef,
    },
    /// Touching a cylinder. At no angle it is parallel to the plane.
    Tangent {
        face: FaceRef,
        angle: Quantity,
        plane: PlaneRef,
    },
    /// Touching a face on the side where a point is.
    Touching {
        face: FaceRef,
        point: PointRef,
    },
    Points {
        one: PointRef,
        two: PointRef,
        three: PointRef,
    },
    /// Through two lines that cross or are parallel.
    Lines {
        one: AxisRef,
        two: AxisRef,
    },
    /// Square to a curve, at a part of its length.
    Across {
        curve: PathRef,
        at: Quantity,
    },

    // Axes.
    /// Of a cylinder or a cone.
    Round {
        face: FaceRef,
    },
    Along {
        line: AxisRef,
    },
    Between {
        one: PointRef,
        two: PointRef,
    },
    /// Where two planes cross.
    Crossing {
        one: PlaneRef,
        two: PlaneRef,
    },
    /// Out of a face, through a point.
    Normal {
        face: FaceRef,
        point: PointRef,
        /// Made by the call after which Fusion tells where the axis meets the face, and not which point it was.
        #[serde(default, skip_serializing_if = "is_false")]
        bare: bool,
    },

    // Points.
    At {
        point: PointRef,
    },
    /// Of a circle or an arc.
    Centre {
        curve: PathRef,
    },
    /// Where two lines cross.
    Meeting {
        one: AxisRef,
        two: AxisRef,
    },
    /// Where a line goes through a plane.
    Piercing {
        line: AxisRef,
        plane: PlaneRef,
    },
    /// Where three planes cross.
    Corner {
        one: PlaneRef,
        two: PlaneRef,
        three: PlaneRef,
    },
    /// On a curve, at a part of its length.
    Part {
        curve: PathRef,
        at: Quantity,
    },
}

impl By {
    /// What it makes, which is also how its name begins.
    pub fn word(&self) -> &'static str {
        match self {
            By::Through { .. }
            | By::Angle { .. }
            | By::About { .. }
            | By::Middle { .. }
            | By::Tangent { .. }
            | By::Touching { .. }
            | By::Points { .. }
            | By::Lines { .. }
            | By::Across { .. } => "Plane",
            By::Round { .. } | By::Along { .. } | By::Between { .. } | By::Crossing { .. } | By::Normal { .. } => {
                "Axis"
            }
            By::At { .. }
            | By::Centre { .. }
            | By::Meeting { .. }
            | By::Piercing { .. }
            | By::Corner { .. }
            | By::Part { .. } => "Point",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointRef {
    /// `O`
    Origin(String),
    /// A point of a sketch: the sketch's feature and the point.
    Sketch([String; 2]),
    /// A corner of a body.
    Vertex(VertexRef),
    /// A construction point, by its feature.
    Feature(String),
}

/// A corner of a body, by the faces that meet in it, as a [`FaceRef`] is one by where it came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VertexRef {
    /// Sorted.
    pub corner: Vec<String>,
    pub at: [f64; 3],
    /// Where it is among those the same faces meet in, if there are others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub among: Option<Among>,
}
