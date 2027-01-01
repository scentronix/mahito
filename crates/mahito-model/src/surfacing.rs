//! Surface features in the document: what is made of surface bodies, or for them.

use serde::{Deserialize, Serialize};

use crate::doc::{EdgeRef, FaceRef, PathRef, ProfileRef, Quantity};
use crate::units::Kind;

/// A feature that makes or changes surface bodies, besides the extrusions and revolves that do so.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "makes", rename_all = "lowercase")]
pub enum Surfacing {
    Patch(Patch),
    Trim(Trim),
    Extend(Extend),
}

/// A flat surface inside an outline: of a profile, or of curves and edges that close.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<ProfileRef>,
    /// In any order. The surface looks to where the first goes round to the left.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub around: Vec<PathRef>,
    /// The way it looks in the design it was read from. Once it is worked out the first of those says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looks: Option<[f64; 3]>,
}

/// Parts of surface bodies taken away, along something that goes on without end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trim {
    pub tool: Tool,
    pub gone: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    /// `XY`, `XZ` or `YZ`.
    Origin(String),
    /// A construction plane, by its feature.
    Plane(String),
    /// Curves of a sketch that go on in one another, in that order, swept square to it both ways.
    Curves(Vec<PathRef>),
    Face(FaceRef),
    /// A surface body.
    Body(String),
}

/// A part of a surface body that a cut leaves apart from the others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub of: String,
    /// Whether it is on the side that the tool does not look to. Once it is worked out this is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<bool>,
    /// Its middle, which tells those on the same side apart.
    pub near: [f64; 3],
}

/// A surface that goes on at some of its free edges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extend {
    pub edges: Vec<EdgeRef>,
    pub distance: Quantity,
    pub going: Going,
    /// Whether the edges beside those go on along themselves. Otherwise what is new is square to its edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aligned: bool,
    /// Whether edges that go on smoothly from those are taken too.
    pub chain: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Going {
    /// The face itself gets larger.
    Natural,
    /// A new face, in the direction the old one has there.
    Tangent,
    /// A new face, square to the old one. Above zero it goes to the side that looks at.
    Perpendicular,
}

macro_rules! walk {
    ($self:expr, $visit:expr $(, $m:tt)?) => {
        match $self {
            Surfacing::Patch(_) | Surfacing::Trim(_) => {}
            Surfacing::Extend(e) => $visit("distance", Kind::Length, & $($m)? e.distance),
        }
    };
}

impl Surfacing {
    pub(crate) fn iter_mut(&mut self, visit: &mut dyn FnMut(&'static str, Kind, &mut Quantity)) {
        walk!(self, visit, mut);
    }

    pub(crate) fn iter<'a>(&'a self, visit: &mut dyn FnMut(&'static str, Kind, &'a Quantity)) {
        walk!(self, visit);
    }

    /// The kind of feature it is to a person and to a collection.
    pub fn word(&self) -> &'static str {
        match self {
            Surfacing::Patch(_) => "Patch",
            Surfacing::Trim(_) => "Trim",
            Surfacing::Extend(_) => "Extend",
        }
    }

    /// What its name begins with.
    pub fn called(&self) -> &'static str {
        match self {
            Surfacing::Patch(_) => "SurfacePatch",
            _ => self.word(),
        }
    }

    pub(crate) fn bodies_mut(&mut self) -> Vec<&mut String> {
        match self {
            Surfacing::Trim(t) => {
                let tool = if let Tool::Body(id) = &mut t.tool { Some(id) } else { None };
                tool.into_iter().chain(t.gone.iter_mut().map(|part| &mut part.of)).collect()
            }
            Surfacing::Patch(_) | Surfacing::Extend(_) => Vec::new(),
        }
    }

    /// Whether it is made from something in this sketch.
    pub fn is_from(&self, sketch: &str) -> bool {
        let along = |refs: &[PathRef]| refs.iter().any(|r| matches!(r, PathRef::Curve([of, _]) if of == sketch));
        match self {
            Surfacing::Patch(patch) => along(&patch.around) || patch.profiles.iter().any(|p| p.sketch == sketch),
            Surfacing::Trim(Trim { tool: Tool::Curves(curves), .. }) => along(curves),
            Surfacing::Trim(_) | Surfacing::Extend(_) => false,
        }
    }

    pub(crate) fn profiles(&self) -> &[ProfileRef] {
        if let Surfacing::Patch(patch) = self { &patch.profiles } else { &[] }
    }
}
