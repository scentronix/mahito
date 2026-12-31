//! What an extrusion or a revolution goes up to, or starts from, as a document has it.

use serde::{Deserialize, Serialize};

use crate::datum::VertexRef;
use crate::doc::{FaceRef, PlaneRef, Quantity};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Until {
    pub what: Target,
    /// So far out of a face, or along the normal of a plane. For a vertex, along that of the profile.
    pub offset: Quantity,
    /// Up to all of the body a face is of, and not only to that face.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chained: bool,
    /// Up to the last surface over the profile instead of the first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub last: bool,
    /// The way to look first, if there is one on both sides. Without it that is along the profile's normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<[f64; 3]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    /// One of the origin's, or a construction plane. A face is a `Face`.
    Plane(PlaneRef),
    /// All of the plane it is a part of, or of a round surface as far as the face goes round it.
    Face(FaceRef),
    /// The first surface of it over each point.
    Body(String),
    /// The plane through it that is parallel to the profile.
    Vertex(VertexRef),
}
