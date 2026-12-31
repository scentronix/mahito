//! What an extrusion or a revolution goes up to, or starts from, as a document has it.

use serde::{Deserialize, Serialize};

use crate::datum::VertexRef;
use crate::doc::{FaceRef, PlaneRef, Quantity};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Until {
    pub what: Target,
    /// So far out of a face, or along the normal of a plane. For a vertex, along that of the profile.
    pub offset: Quantity,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    /// One of the origin's, or a construction plane. A face is a `Face`.
    Plane(PlaneRef),
    /// All of the plane that it is a part of.
    Face(FaceRef),
    /// The plane through it that is parallel to the profile.
    Vertex(VertexRef),
}
