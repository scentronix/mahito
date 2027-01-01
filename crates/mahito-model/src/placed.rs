//! Holes that no sketch has a point for: by where they are on a flat face or a construction plane.

use serde::{Deserialize, Serialize};

use crate::doc::{EdgeRef, PlaneRef, Quantity};
use crate::place::Axes;

/// Where the holes of a feature are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Spots {
    /// At points of a sketch.
    Sketch { sketch: String, points: Vec<String> },
    /// One, by itself.
    Placed(Box<Placed>),
}

/// Goes in against the normal of what it is on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub on: PlaneRef,
    pub by: Position,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    Point(Held),
    /// So far from one straight edge or two, seen as lines without an end, on the side of each where `hint` is. With
    /// one it is square across from there.
    Edges {
        hint: Held,
        one: Away,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        two: Option<Box<Away>>,
    },
    /// In the middle of a circle or an arc.
    Centre(EdgeRef),
    /// On a straight edge, at an end as it runs here or halfway.
    Edge {
        edge: EdgeRef,
        part: Part,
    },
}

/// A point on a face. It keeps its distance to the middle of that, as in Fusion, so it moves when the face grows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub at: [f64; 3],
    /// The middle of the face and the axes it is measured in, as they were when the point was there. Of a construction
    /// plane, where that was. Missing until it is worked out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Axes>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Away {
    pub edge: EdgeRef,
    /// Below zero it is on the other side.
    pub distance: Quantity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Start,
    Middle,
    End,
}

impl Part {
    /// The same of an edge that runs the other way.
    pub fn other(self) -> Part {
        match self {
            Part::Start => Part::End,
            Part::Middle => Part::Middle,
            Part::End => Part::Start,
        }
    }
}

impl Held {
    pub fn new(at: [f64; 3]) -> Held {
        Held { at, from: None }
    }
}
