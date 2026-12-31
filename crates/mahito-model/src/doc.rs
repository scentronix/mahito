//! The document: what a project file holds. Everything in it is text meant to be read, compared
//! and kept in version control; all geometry is worked out from it.

use mahito_kernel::curves::Stretch;
use mahito_kernel::{Frame, V3};
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::datum::{By, Datum, PointRef};
use crate::definition::names_long_sides;
use crate::material::Material;
use crate::sheet::{Rule, Sheet};
use crate::sketch::Sketch;
use crate::units::{Kind, Units, evaluate};
pub use crate::until::{Target, Until};

/// The versions of the file format that are read. A document is of the oldest that says all there is in it: the second
/// with a tapped hole, which the first Mahitos read as a plain one, or with where a part was before it was moved or
/// since when it is pinned, which they forget, the third with a list of the bodies a feature keeps to, which they
/// leave out or read otherwise, or with copies that touch, which they make one body, the fourth with an ellipse, a
/// spline or a curve that is held in place, for those before it to say that it needs a newer one, the fifth with
/// materials, with where a sketch on a face or on a plane parallel to one lies, with which face a curve came or with
/// which way a pattern goes, which they leave out, or with what is there for construction but planes parallel to an
/// origin plane or a face, and what is built on it, a joint on a corner or on the origin of a part, a pattern or
/// mirror of components, or of a fillet, chamfer, shell or combine, a pattern that leaves copies out, goes to both
/// sides, along a path or has none in a row, a circle whose angle none can have, a mirror that joins, or one of the
/// ways to extrude and revolve that came after those, which they do not know, or with a joint that they have beside
/// the middle of a face, or with a curve from a file that looks down or an edge that runs as in Fusion, which they
/// would turn round, or with a chain of joints that is driven as in Fusion, which they would put elsewhere, or with a
/// side of several curves that is one face, which they would cut up, and the sixth with sheet metal, which they cannot
/// read. All others are of the first.
pub const FORMAT: u32 = 6;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// Marks the file as Mahito's, and says which format it is in.
    pub mahito: u32,
    pub name: String,
    #[serde(default)]
    pub units: Units,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Parameter>,
    /// The first is the root component.
    pub components: Vec<Component>,
    /// How sheet metal is made here. A component says which one it goes by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    pub timeline: Vec<Feature>,
    /// What bodies are called, by the feature that made them: `f2:0`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub bodies: std::collections::BTreeMap<String, String>,
    /// Which piece is which body where a feature cut one apart, so that they do not trade places when
    /// another becomes the largest: by the feature, the body and the how manieth time.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub splits: std::collections::BTreeMap<String, Vec<Piece>>,
    /// The patterns and mirrors with copies of new bodies that touch each other. Up to 0.1.3 those were one
    /// body, so in a document of then they are missing here.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub touching: std::collections::BTreeSet<String>,
    /// What there is besides the steel that everything is made of when nothing is said.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<Material>,
    /// What bodies are made of, where that is not steel.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub made_of: std::collections::BTreeMap<String, String>,
    /// Which copy of a pattern or mirror a body is, by what it is a copy of and its place there: `f1:0 f3@2,0`.
    /// What it is made of goes by that, as its id shifts when there come more. Empty for one that is gone.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub copies: std::collections::BTreeMap<String, String>,
    /// Which of a component's placements a copy by a pattern is, by the pattern, the occurrence and the place there:
    /// the 3 of `wheel:3` for `f4:f2:1,0`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub numbers: std::collections::BTreeMap<String, u32>,
    /// Counters for the names Fusion-style numbering hands out.
    #[serde(default)]
    pub counters: std::collections::BTreeMap<String, u32>,
}

/// A parameter the designer named.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    pub name: String,
    pub expression: String,
    pub kind: ParameterKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParameterKind {
    Length,
    Angle,
    Scalar,
}

impl From<ParameterKind> for Kind {
    fn from(kind: ParameterKind) -> Kind {
        match kind {
            ParameterKind::Length => Kind::Length,
            ParameterKind::Angle => Kind::Angle,
            ParameterKind::Scalar => Kind::Scalar,
        }
    }
}

impl From<Kind> for ParameterKind {
    fn from(kind: Kind) -> ParameterKind {
        match kind {
            Kind::Length => ParameterKind::Length,
            Kind::Angle => ParameterKind::Angle,
            Kind::Scalar => ParameterKind::Scalar,
        }
    }
}

/// A dimension of a feature or sketch: a parameter in its own right, named `d1`, `d2`, ...
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Quantity {
    pub name: String,
    pub expression: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub id: String,
    pub name: String,
    /// What new bodies in it will be made of, where that is not steel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// The sheet metal rule it goes by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub id: String,
    pub name: String,
    /// The component it belongs to; its coordinates are that component's.
    pub component: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    /// Whether an edge of a body it made or changed runs another way than up to 0.1.4 because its profile says so, as
    /// was found when it was last worked out, or whether its copies turn another way about a round face, or whether the
    /// parts of a joint stand elsewhere as it is driven. Of one that is suppressed or fails, whether that may be so. What
    /// other changes since then turned round does not count, as in a mirror or where a join makes two ends one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub otherwise: bool,
    /// Whether a joint sits elsewhere on a face than up to 0.1.4, or may do so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub elsewhere: bool,
    #[serde(flatten)]
    pub what: What,
}

impl Feature {
    /// The component that what it refers to is in.
    pub fn home(&self) -> &str {
        self.what.home().unwrap_or(&self.component)
    }

    /// Gives a joint another motion. As in Fusion its name goes along, unless it was given one.
    pub fn set_motion(&mut self, motion: Motion) {
        let number = self.name.strip_prefix(self.what.word()).and_then(|rest| rest.strip_prefix(' '));
        let number = number.filter(|n| n.parse::<u32>().is_ok()).map(str::to_owned);
        if let What::Joint(joint) = &mut self.what {
            joint.motion = motion;
        }
        if let Some(number) = number {
            self.name = format!("{} {number}", self.what.word());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum What {
    Sketch(Sketch),
    Plane(Plane),
    /// Another construction plane, a construction axis or a construction point.
    Datum(Datum),
    Extrude(Extrude),
    Revolve(Revolve),
    Sweep(Sweep),
    Loft(Loft),
    Hole(Hole),
    Thread(Threaded),
    Fillet(Fillet),
    Chamfer(Chamfer),
    Shell(Shell),
    Combine(Combine),
    Mirror(Mirror),
    Rectangular(Rectangular),
    Circular(Circular),
    Along(PathPattern),
    Sheet(Sheet),
    /// A component placed in another.
    Occurrence(Occurrence),
    Joint(Joint),
}

impl Quantity {
    /// Whether it is an angle of zero, whatever the parameters are.
    pub fn stays_zero(&self) -> bool {
        let none = &mut |_: &str| Err(String::new());
        evaluate(&self.expression, Kind::Angle, Units::Millimetres, none).is_ok_and(|value| value == 0.0)
    }
}

impl What {
    /// How many numbers of dimensions Fusion uses up without showing them, after those it shows: a tapped
    /// hole takes two for the offset and length of its thread, also when that goes all the way, a construction
    /// plane with a dimension one for its `ExtraOffset`, a pattern of one row one for the distance of the other,
    /// and a mirror two.
    pub fn unseen(&self) -> u32 {
        match self {
            What::Hole(Hole { thread: Some(Thread { reach: None, .. }), .. }) => 2,
            What::Plane(_) | What::Rectangular(Rectangular { two: None, .. }) => 1,
            What::Datum(Datum { by: By::Angle { .. } | By::About { .. } | By::Tangent { .. } | By::Across { .. } }) => {
                1
            }
            What::Mirror(_) => 2,
            _ => 0,
        }
    }

    /// The profiles that it sweeps, and whether curves that go on in each other make one side: see
    /// [`Extrude::joined`].
    fn swept(&self) -> Option<(&[ProfileRef], bool)> {
        match self {
            What::Extrude(Extrude { profiles, joined, .. })
            | What::Revolve(Revolve { profiles, joined, .. })
            | What::Sweep(Sweep { profiles, joined, .. }) => Some((profiles, *joined)),
            _ => None,
        }
    }

    /// Whether its edges run, its copies turn or its ends sit as in Fusion: see [`Extrude::forward`],
    /// [`Circular::forward`] and [`JointEnd::centred`].
    pub(crate) fn is_forward(&self) -> bool {
        match self {
            What::Extrude(Extrude { forward, .. })
            | What::Revolve(Revolve { forward, .. })
            | What::Sweep(Sweep { forward, .. })
            | What::Circular(Circular { forward, .. }) => *forward,
            What::Joint(j) => j.one.centred || j.two.centred,
            _ => false,
        }
    }

    /// The component that what it refers to is in, if it says one.
    pub fn home(&self) -> Option<&str> {
        match self {
            What::Extrude(e) => e.home.as_deref(),
            What::Revolve(r) => r.home.as_deref(),
            _ => None,
        }
    }

    /// The bodies that a join, cut or intersection keeps to, if it has a list of them.
    pub fn participants(&self) -> Option<&Vec<String>> {
        match self {
            What::Extrude(e) if e.operation != Operation::New => e.bodies.as_ref(),
            What::Revolve(r) if r.operation != Operation::New => r.bodies.as_ref(),
            What::Sweep(s) if s.operation != Operation::New => s.bodies.as_ref(),
            What::Loft(l) if l.operation != Operation::New => l.bodies.as_ref(),
            What::Hole(h) => h.bodies.as_ref(),
            _ => None,
        }
    }

    /// The same to change it; none for a feature that neither joins, cuts nor intersects.
    pub fn participants_mut(&mut self) -> Option<&mut Option<Vec<String>>> {
        match self {
            What::Extrude(e) if e.operation != Operation::New => Some(&mut e.bodies),
            What::Revolve(r) if r.operation != Operation::New => Some(&mut r.bodies),
            What::Sweep(s) if s.operation != Operation::New => Some(&mut s.bodies),
            What::Loft(l) if l.operation != Operation::New => Some(&mut l.bodies),
            What::Hole(h) => Some(&mut h.bodies),
            _ => None,
        }
    }

    /// The features whose doing it repeats.
    pub(crate) fn repeated(&self) -> &[String] {
        let (What::Mirror(Mirror { what, .. })
        | What::Rectangular(Rectangular { what, .. })
        | What::Circular(Circular { what, .. })
        | What::Along(PathPattern { what, .. })) = self
        else {
            return &[];
        };
        match what {
            Repeated::Features(ids) => ids,
            Repeated::Bodies(_) | Repeated::Occurrences(_) => &[],
        }
    }

    /// The occurrences that it places again.
    pub fn repeated_parts(&self) -> &[String] {
        match self {
            What::Mirror(Mirror { what: Repeated::Occurrences(ids), .. })
            | What::Rectangular(Rectangular { what: Repeated::Occurrences(ids), .. })
            | What::Circular(Circular { what: Repeated::Occurrences(ids), .. })
            | What::Along(PathPattern { what: Repeated::Occurrences(ids), .. }) => ids,
            _ => &[],
        }
    }

    /// Whether a pattern or mirror does it again on its copies of what it was done to. It has no solid of
    /// its own to repeat.
    pub(crate) fn is_done_again(&self) -> bool {
        matches!(self, What::Fillet(_) | What::Chamfer(_) | What::Shell(_) | What::Combine(_))
    }

    /// Everything that names a body.
    fn bodies_mut(&mut self) -> Vec<&mut String> {
        match self {
            What::Shell(s) => s.bodies.iter_mut().collect(),
            What::Combine(c) => std::iter::once(&mut c.target).chain(&mut c.tools).collect(),
            What::Mirror(Mirror { what: Repeated::Bodies(ids), .. })
            | What::Rectangular(Rectangular { what: Repeated::Bodies(ids), .. })
            | What::Circular(Circular { what: Repeated::Bodies(ids), .. })
            | What::Along(PathPattern { what: Repeated::Bodies(ids), .. }) => ids.iter_mut().collect(),
            _ => self.participants_mut().into_iter().flatten().flatten().collect(),
        }
    }

    /// What the feature's default name begins with.
    pub fn called(&self) -> &'static str {
        match self {
            What::Sheet(s) => s.called(),
            _ => self.word(),
        }
    }

    /// The kind of feature it is to a person and to a collection.
    pub fn word(&self) -> &'static str {
        match self {
            What::Sketch(_) => "Sketch",
            What::Plane(_) => "Plane",
            What::Datum(d) => d.by.word(),
            What::Extrude(_) => "Extrude",
            What::Revolve(_) => "Revolve",
            What::Sweep(_) => "Sweep",
            What::Loft(_) => "Loft",
            What::Hole(_) => "Hole",
            What::Thread(_) => "Thread",
            What::Fillet(_) => "Fillet",
            What::Chamfer(_) => "Chamfer",
            What::Shell(_) => "Shell",
            What::Combine(_) => "Combine",
            What::Mirror(_) => "Mirror",
            What::Rectangular(_) => "R-Pattern",
            What::Circular(_) => "C-Pattern",
            What::Along(_) => "PathPattern",
            What::Sheet(s) => s.word(),
            What::Occurrence(_) => "Component",
            What::Joint(j) => match j.motion {
                Motion::Rigid => "Rigid",
                Motion::Revolute { .. } => "Revolute",
                Motion::Slider { .. } => "Slider",
            },
        }
    }

    /// What the number in that name counts. Fusion counts every kind in each component on its own. Here only
    /// axes, points and sheet metal are, since a document of before they were there has to give its next feature the
    /// name it always did. Joints of every kind are numbered together, and so are flanges and hems.
    pub fn counter(&self, component: &str) -> String {
        match (self, self.word()) {
            (What::Joint(_), _) => "Joint".into(),
            (What::Sheet(s), _) if s.is_flange() => format!("Flange:{component}"),
            (What::Sheet(_), word) | (_, word @ ("Axis" | "Point")) => format!("{word}:{component}"),
            (_, word) => word.into(),
        }
    }
}

// --- references --------------------------------------------------------------------------------

/// A face, by where it came from. A face can be cut in two, and then both pieces came from there.
/// What tells them apart stays when one of them goes, so that it is found again if it comes back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceRef {
    pub face: String,
    /// A point on it.
    pub at: [f64; 3],
    /// The faces around it, if others came from the same place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beside: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub among: Option<Among>,
}

/// Where one of several things from the same place is among them. That tells those apart that have
/// the same around them, also when all of them move.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Among {
    pub of: usize,
    /// From the middle of them all to this one.
    pub off: [f64; 3],
}

/// One of the bodies that a feature left of one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub body: String,
    /// The faces it had when it was first made, and where it was then.
    pub faces: Vec<String>,
    pub among: Among,
    /// The piece it was part of until then. Missing: the body itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// What a feature left of one body, at one time that it cut it.
pub(crate) struct Split<'a> {
    pub key: &'a str,
    pub by: &'a str,
    pub body: &'a str,
    pub pieces: &'a [Piece],
}

impl<'a> Split<'a> {
    /// Each piece that was cut off, and what it was part of.
    pub fn off(&self) -> impl Iterator<Item = (&'a str, &'a str)> + use<'a> {
        let body = self.body;
        let off = self.pieces.iter().filter(move |piece| piece.body != body);
        off.map(move |piece| (piece.body.as_str(), piece.from.as_deref().unwrap_or(body)))
    }
}

/// What every piece was cut from.
pub(crate) struct Origins<'a>(std::collections::BTreeMap<&'a str, &'a str>);

impl<'a> Origins<'a> {
    /// A body, what it was cut from, what that was cut from, and so on.
    pub fn of(&self, body: &'a str) -> impl Iterator<Item = &'a str> {
        // No further than there are pieces, should two of them ever name each other.
        std::iter::successors(Some(body), |at| self.0.get(at).copied()).take(1 + self.0.len())
    }
}

/// An edge, by the faces it lies between, and likewise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeRef {
    pub between: [String; 2],
    /// Its middle.
    pub at: [f64; 3],
    /// The faces at its ends, if others lie between the same two.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beside: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub among: Option<Among>,
    /// Which way it runs there, with the first of the two faces on its left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<[f64; 3]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaneRef {
    /// `XY`, `XZ` or `YZ`.
    Origin(String),
    /// A construction plane, by its feature.
    Feature(String),
    Face(FaceRef),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AxisRef {
    /// `X`, `Y` or `Z`.
    Origin(String),
    /// A line of a sketch: the sketch's feature and the line.
    Line([String; 2]),
    Edge(EdgeRef),
    /// The axis of a round face.
    Face(FaceRef),
    /// A construction axis, by its feature.
    Feature(String),
}

/// A profile, by the curves round it. A feature with several has one for each part of them that the
/// curves round all of it make: a curve that only runs between two of them is not in any.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileRef {
    pub sketch: String,
    /// Sorted.
    pub curves: Vec<String>,
    /// The same in the order they are in round it, with a minus where one has it on its right. Missing:
    /// this is a profile as it was picked, and nobody has looked yet which others it touches.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loops: Vec<Vec<String>>,
    pub at: [f64; 2],
    /// If curves round it hang on the corners of an outline: whether that had turned over when it was last found,
    /// and its area then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hung: Option<(bool, f64)>,
}

/// A flat face that a feature is made from as it would be from a profile, with its normal out of the body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    #[serde(flatten)]
    pub face: FaceRef,
    /// The faces across each of its edges, sorted, as they were when it was picked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub round: Vec<String>,
}

// --- features ----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    New,
    Join,
    Cut,
    Intersect,
}

/// A plane parallel to another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    pub from: PlaneRef,
    pub offset: Quantity,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extrude {
    /// The component its profiles, and what it starts from or goes up to, are in, if that is not its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    pub profiles: Vec<ProfileRef>,
    /// Flat faces that count as profiles too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<Area>,
    /// Curves that do not close, for a wall along them. There are no profiles or faces then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Line>,
    /// Missing: all that is in the profiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thin: Option<Thin>,
    pub operation: Operation,
    /// Where it begins, if that is not at its profiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Start>,
    pub extent: Extent,
    /// The bodies a join, cut or intersection keeps to: those it was given, or changed when it was made. None
    /// at all for a join that met nothing. Missing in an older document: all it meets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<Vec<String>>,
    /// Whether arcs of one circle, and lines in one line, that follow each other make one side, as in Fusion. Those of
    /// a feature that was made up to 0.1.4 have a side each, for what stands on them to stay as it was.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joined: bool,
    /// Whether the edges on its profile run as in Fusion. Those of a feature that was made up to 0.1.4 do not all, and
    /// joints, patterns and axes on them have to stay as they were.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forward: bool,
}

/// Lines and arcs of a sketch, one after the other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub sketch: String,
    pub curves: Vec<String>,
}

/// Walls along the outlines of what is extruded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thin {
    pub one: Wall,
    /// The wall of the second side, where an extrusion has two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two: Option<Wall>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wall {
    pub place: Place,
    pub thickness: Quantity,
}

/// Where a wall is, seen from the outline it goes along. Inside an open one is what it bounds with a line
/// from end to end, or else what is to its left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Inside,
    Centre,
    Outside,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Start {
    /// So far along the normal of the profiles, which count as if they were there.
    Offset(Quantity),
    /// At a plane or a flat face, which can be anywhere over or under them.
    On(Box<Until>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Extent {
    /// One way along the sketch's normal; a negative distance goes the other way.
    Distance {
        distance: Quantity,
        taper: Quantity,
    },
    /// Both ways. `full` means the distance is the whole length and not each side's.
    Symmetric {
        distance: Quantity,
        taper: Quantity,
        full: bool,
    },
    /// Up to something, whichever way that is.
    To {
        until: Box<Until>,
        taper: Quantity,
    },
    Sides {
        one: Side,
        two: Side,
    },
    /// Through everything: along the normal, against it, or both.
    All {
        direction: Direction,
    },
}

impl Extrude {
    /// Whether it has something that only the fifth format knows.
    pub(crate) fn is_late(&self) -> bool {
        let late = |side: &Side| !matches!(side.end, Far::Distance(_)) || !side.taper.stays_zero();
        self.home.is_some()
            || self.start.is_some()
            || !self.faces.is_empty()
            || self.thin.is_some()
            || match &self.extent {
                Extent::To { .. } => true,
                Extent::Symmetric { taper, .. } => !taper.stays_zero(),
                Extent::Sides { one, two } => late(one) || late(two),
                Extent::Distance { .. } | Extent::All { .. } => false,
            }
    }

    /// Whether where it begins or ends depends on something else than its profiles.
    pub(crate) fn is_bound(&self) -> bool {
        matches!(self.start, Some(Start::On(_)))
            || matches!(self.extent, Extent::To { .. })
            || matches!(&self.extent, Extent::Sides { one, two } if one.until().or(two.until()).is_some())
    }
}

impl Extent {
    /// What its ends go up to.
    pub(crate) fn untils(&self) -> Vec<&Until> {
        match self {
            Extent::To { until, .. } => vec![until],
            Extent::Sides { one, two } => [one, two].into_iter().filter_map(Side::until).collect(),
            Extent::Distance { .. } | Extent::Symmetric { .. } | Extent::All { .. } => Vec::new(),
        }
    }

    pub(crate) fn untils_mut(&mut self) -> Vec<&mut Until> {
        fn to(side: &mut Side) -> Option<&mut Until> {
            if let Far::To(until) = &mut side.end { Some(until) } else { None }
        }
        match self {
            Extent::To { until, .. } => vec![until],
            Extent::Sides { one, two } => [one, two].into_iter().filter_map(to).collect(),
            Extent::Distance { .. } | Extent::Symmetric { .. } | Extent::All { .. } => Vec::new(),
        }
    }

    /// Whether it goes through everything, on one side at least.
    pub(crate) fn is_endless(&self) -> bool {
        let all = |side: &Side| side.end == Far::All {};
        matches!(self, Extent::All { .. }) || matches!(self, Extent::Sides { one, two } if all(one) || all(two))
    }
}

/// One side of an extrusion that goes both ways.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Side {
    #[serde(flatten)]
    pub end: Far,
    pub taper: Quantity,
}

/// How far something goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Far {
    Distance(Quantity),
    To(Box<Until>),
    /// Through everything.
    All {},
}

impl Side {
    pub fn until(&self) -> Option<&Until> {
        if let Far::To(until) = &self.end { Some(until) } else { None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Positive,
    Negative,
    Both,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Revolve {
    /// As of an extrusion, and its axis too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    pub profiles: Vec<ProfileRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<Area>,
    pub axis: AxisRef,
    pub operation: Operation,
    /// Towards the normal of the profile's plane, unless it is below zero.
    pub angle: Quantity,
    /// The same against the normal, where that has an angle of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<Quantity>,
    /// Until it meets this instead. The angle then counts for nothing, as in Fusion, which keeps one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Target>,
    #[serde(default)]
    pub symmetric: bool,
    /// As for an extrusion.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forward: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<Vec<String>>,
    /// As for an extrusion.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joined: bool,
}

impl Revolve {
    /// Whether it has something that only the fifth format knows.
    pub(crate) fn is_late(&self) -> bool {
        self.home.is_some() || self.against.is_some() || !self.faces.is_empty() || self.to.is_some()
    }
}

/// Profiles that go along a path and keep their place beside it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sweep {
    pub profiles: Vec<ProfileRef>,
    /// Lines and arcs that connect, in any order.
    pub path: Vec<PathRef>,
    pub operation: Operation,
    /// How much of the path it takes: 1 for everything. With the profile in the middle of the path
    /// that is of the side its plane looks to.
    pub one: Quantity,
    /// Whether the path only goes the other way. Fusion then calls its distance the one against.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub against: bool,
    /// The same for the other side, where there is one. Of a closed path both are parts of all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two: Option<Quantity>,
    pub twist: Quantity,
    pub taper: Quantity,
    /// Whether the profile keeps facing the way it did, instead of turning with the path.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parallel: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<Vec<String>>,
    /// As for an extrusion.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joined: bool,
    /// As for an extrusion.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forward: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathRef {
    /// A curve of a sketch: the sketch's feature and the curve.
    Curve([String; 2]),
    Edge(EdgeRef),
}

/// Sides that run from one section to the next, through all of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loft {
    pub sections: Vec<Section>,
    pub operation: Operation,
    /// Whether it goes on from the last section to the first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub through: Through,
    /// How the sides leave the first section, and come to the last. Missing: by themselves, and to a
    /// point with a sharp tip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<EndCondition>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Through {
    Profiles(Vec<ProfileRef>),
    Face(FaceRef),
    /// A point of a sketch: the sketch's feature and the point.
    Point([String; 2]),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum EndCondition {
    /// At an angle to the normal of the section.
    Direction { angle: Quantity, weight: Quantity },
    /// Level with the sketch of a point.
    Tangent { weight: Quantity },
}

/// Holes at points of a sketch, going into the material behind it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hole {
    pub sketch: String,
    pub points: Vec<String>,
    pub diameter: Quantity,
    pub tip: Quantity,
    /// Missing: through everything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<Head>,
    /// Missing: a plain hole. A tapped one is as wide as its thread leaves it, whatever its diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<Thread>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Head {
    Counterbore { diameter: Quantity, depth: Quantity },
    Countersink { diameter: Quantity, angle: Quantity },
}

/// A thread by its names in Fusion's lists, which `thread::measures` knows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    /// The standard: `ISO Metric profile`.
    pub of: String,
    /// `M10x1.5`
    pub designation: String,
    /// `6H`
    pub class: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left: bool,
    /// Of a tapped hole's, the one in its name: `Hole1-Thread3`. A thread of its own has a name, and 0 here.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub number: u32,
    /// Missing: all along the cylinder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<Reach>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The part of a cylinder that has a thread, from the end it starts at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reach {
    pub offset: Quantity,
    pub length: Quantity,
}

/// Threads on round faces that are there already. It stays a smooth cylinder, but one as wide as the
/// thread is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Threaded {
    pub faces: Vec<FaceRef>,
    pub thread: Thread,
    /// In a hole, not on a shaft.
    pub inside: bool,
    /// The end that a thread starts at which does not have all of the cylinder.
    #[serde(default)]
    pub end: End,
}

/// An end of a cylinder: the one its axis points to, or the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    #[default]
    High,
    Low,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeSet {
    pub edges: Vec<EdgeRef>,
    /// The radius of a fillet, the distance of a chamfer.
    pub size: Quantity,
    /// A chamfer's distance on the second face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Quantity>,
    /// Whether it carries on round smooth corners.
    pub chain: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fillet {
    pub sets: Vec<EdgeSet>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chamfer {
    pub sets: Vec<EdgeSet>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shell {
    /// The faces left open.
    pub faces: Vec<FaceRef>,
    /// Bodies hollowed without an opening.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<String>,
    pub thickness: Quantity,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Combine {
    pub target: String,
    pub tools: Vec<String>,
    pub operation: Operation,
    #[serde(default)]
    pub keep: bool,
}

/// What a mirror or pattern repeats: whole bodies, or the effect of earlier features.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeated {
    Bodies(Vec<String>),
    Features(Vec<String>),
    /// Components where they are placed: each copy is one more placement of the same.
    Occurrences(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mirror {
    pub what: Repeated,
    pub plane: PlaneRef,
    /// Whether each body becomes one with its image.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub combine: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub axis: AxisRef,
    pub count: Quantity,
    pub distance: Quantity,
    /// Which way it goes along a line or an edge, if there is more than one it could be.
    #[serde(default, skip_serializing_if = "Way::is_drawn")]
    pub way: Way,
    /// Whether it goes to both sides of the original.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub symmetric: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rectangular {
    pub what: Repeated,
    pub one: Row,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two: Option<Row>,
    /// Whether the distances are the whole length of a row and not the gap between two.
    #[serde(default)]
    pub whole: bool,
    /// The copies that are left out, by their place in each of the two directions, counted from the original.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<[i64; 2]>,
}

impl Row {
    /// How many of so many come before the original. To both sides an even number has one more in the way it goes.
    pub fn before(&self, count: u32) -> u32 {
        if self.symmetric { count.saturating_sub(1) / 2 } else { 0 }
    }
}

impl Circular {
    /// How many of so many come before the original: to both sides one more than after it, if it has to be.
    pub fn before(&self, count: u32) -> u32 {
        if self.symmetric { count / 2 } else { 0 }
    }
}

impl Rectangular {
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        std::iter::once(&self.one).chain(&self.two)
    }

    pub(crate) fn rows_mut(&mut self) -> impl Iterator<Item = &mut Row> {
        std::iter::once(&mut self.one).chain(&mut self.two)
    }
}

/// How it is told which way a row goes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// As its line or edge is drawn. So it is in an older document, and where that is the way in Fusion too.
    #[default]
    Drawn,
    /// As in Fusion, by the rules that are known of it.
    Fusion,
    /// With the first of these faces on the left of its edge and the second on the right, seen from outside, unless
    /// another direction crosses it. A pull has read that, and the rules say otherwise or nothing. A direction would
    /// not do: once a body has turned, nobody can say which of the two ways it was.
    Read([String; 2]),
}

impl Way {
    fn is_drawn(&self) -> bool {
        *self == Way::Drawn
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Circular {
    pub what: Repeated,
    pub axis: AxisRef,
    pub count: Quantity,
    pub angle: Quantity,
    #[serde(default)]
    pub symmetric: bool,
    /// Whether it turns about a round face by the rules that are known of Fusion. One of up to 0.1.4 goes away from the
    /// tip of a cone, for one, and its copies have to stay where they are.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forward: bool,
    /// The copies that are left out, by their place, counted from the original.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<i64>,
    /// Whether its angle was changed to one that no circle can have, so that there is none. One from before Mahito
    /// looked can go round further all the same.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub impossible: bool,
}

/// Copies along a path, from where that begins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathPattern {
    pub what: Repeated,
    /// Lines and arcs that connect, as for a sweep.
    pub path: Vec<PathRef>,
    pub count: Quantity,
    pub distance: Quantity,
    /// Whether the distance is that of the last copy and not the gap between two.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// Whether they go to both sides of the original.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub symmetric: bool,
    /// Whether the copies turn as the path does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turned: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Occurrence {
    /// The component placed here.
    pub places: String,
    /// Which of that component's placements this is: the 2 of `wheel:2`.
    pub number: u32,
    /// Where it was put, row by row; a joint can move it from there.
    pub transform: [f64; 16],
    /// Where it was put at first, if it was moved since. It goes back there when it is grounded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed: Option<[f64; 16]>,
    /// Grounded to its parent, which new parts often are without being asked.
    #[serde(default)]
    pub grounded: bool,
    /// Each time that it was pinned where it is, or let go, in the order of the timeline.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<Pin>,
}

impl Occurrence {
    /// Puts it there, and keeps where it was put at first.
    pub fn move_to(&mut self, place: &Frame) {
        let placed = self.placed.unwrap_or(self.transform);
        self.transform = if place.near(&Frame::from_matrix(&placed), 1e-9) { placed } else { place.matrix() };
        self.placed = (placed != self.transform).then_some(placed);
    }
}

/// That an occurrence is pinned, or let go. It is a step in the timeline of its own, so it counts for the
/// joints that come later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    /// The feature it comes after.
    pub after: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    /// The part that moves to meet the other.
    pub one: JointEnd,
    pub two: JointEnd,
    pub motion: Motion,
    pub offset: Quantity,
    pub angle: Quantity,
    #[serde(default)]
    pub flip: bool,
    /// Whether what it is driven to moves all that hangs on its first part, as in Fusion. In a document of up to 0.1.4
    /// that is only what did when it was made, and the parts have to stay where they were.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub carries: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JointEnd {
    /// The occurrence it is on; none for the root component's own bodies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<String>,
    pub on: Spot,
    /// Whether it is in the middle that Fusion gives a flat face. In a document of before the fifth format it can
    /// be beside that on a face with a slant or an arc, and has to stay where it was.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub centred: bool,
}

/// The middle of a flat face or of a round edge, or a point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Spot {
    Face(FaceRef),
    Edge(EdgeRef),
    Point(PointRef),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Motion {
    Rigid,
    Revolute { axis: Along, value: f64 },
    Slider { axis: Along, value: f64 },
}

impl Motion {
    pub fn value(self) -> Option<f64> {
        match self {
            Motion::Rigid => None,
            Motion::Revolute { value, .. } | Motion::Slider { value, .. } => Some(value),
        }
    }

    pub fn drive(&mut self, to: impl FnOnce(f64) -> f64) {
        if let Motion::Revolute { value, .. } | Motion::Slider { value, .. } = self {
            *value = to(*value);
        }
    }

    pub(crate) fn at_rest(mut self) -> Motion {
        self.drive(|_| 0.0);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Along {
    X,
    Y,
    Z,
}

impl Along {
    /// This axis of a frame.
    pub fn of(self, frame: &Frame) -> V3 {
        match self {
            Along::X => frame.x,
            Along::Y => frame.y,
            Along::Z => frame.z,
        }
    }
}

// --- reading and changing ----------------------------------------------------------------------

/// At the end of the id of a body that was several copies which touch, in an older document.
const PARTED: &str = "*";

fn constructed(axis: &AxisRef) -> bool {
    matches!(axis, AxisRef::Feature(_))
}

/// What the plane at the start of a row of parallel ones is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Origin,
    Face,
    /// A construction plane that is not parallel to what it is made from.
    Datum,
    /// The same, square to a curve. A sketch right on it has its origin on the curve.
    Across,
}

/// The component every document has.
pub const ROOT: &str = "root";

/// A name as Fusion gives it out: with the lowest number behind it that is free, if it is taken.
fn numbered(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let others = (1..).map(|n| format!("{name} ({n})"));
    std::iter::once(name.to_owned()).chain(others).find(|name| !taken(name)).unwrap_or_default()
}

impl Document {
    pub fn new(name: &str, units: Units) -> Document {
        Document {
            mahito: 1,
            name: name.to_owned(),
            units,
            parameters: Vec::new(),
            components: vec![Component { id: ROOT.into(), name: name.to_owned(), material: None, rule: None }],
            rules: Vec::new(),
            timeline: Vec::new(),
            bodies: Default::default(),
            splits: Default::default(),
            touching: Default::default(),
            materials: Vec::new(),
            made_of: Default::default(),
            copies: Default::default(),
            numbers: Default::default(),
            counters: Default::default(),
        }
    }

    pub fn from_json(text: &str) -> Result<Document, String> {
        let json: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("It is not JSON: {e}."))?;
        let version = json
            .get("mahito")
            .and_then(serde_json::Value::as_u64)
            .ok_or("It is not a Mahito document: it has no \"mahito\" field.")?;
        if version > u64::from(FORMAT) {
            return Err(format!("It is in format {version}, and this Mahito reads up to {FORMAT}. Use a newer one."));
        }
        let mut doc: Document =
            serde_json::from_str(text).map_err(|e| format!("It does not read as a Mahito document: {e}."))?;
        for i in 0..doc.timeline.len() {
            if json["timeline"][i]["pinned"] == true {
                doc.pin_as_before(i);
            }
        }
        match doc.unknown_material() {
            Some(name) => Err(format!("Something in it is made of '{name}', which is not in its materials.")),
            None => Ok(doc),
        }
    }

    /// The first format only says that a part is pinned, and not since when. Fusion refuses a joint whose first
    /// part is, so it can only be after the last of those. In another component than the root it pins none, but
    /// being grounded comes to the same.
    fn pin_as_before(&mut self, i: usize) {
        let id = self.timeline[i].id.clone();
        let first = |f: &Feature| matches!(&f.what, What::Joint(j) if j.one.occurrence.as_ref() == Some(&id));
        let last = self.timeline.iter().rposition(first).unwrap_or(i);
        if self.timeline[i].component == ROOT {
            self.pin(&id, last + 1, true);
        } else if let What::Occurrence(o) = &mut self.timeline[i].what {
            o.grounded = true;
        }
    }

    /// Whether curves round what this feature sweeps go on in each other, and if so whether they make one side.
    pub(crate) fn long_sides(&self, what: &What) -> Option<bool> {
        let (profiles, joined) = what.swept()?;
        let goes_on = |r: &ProfileRef| {
            let sketch = self.sketch(&r.sketch)?;
            let curve = |name: &String| {
                let (id, back) = name.strip_prefix('-').map_or((name.as_str(), false), |id| (id, true));
                let drawn = Stretch::from(sketch.geometry(sketch.curve(id)?)).settled();
                Some(if back { drawn.reversed() } else { drawn })
            };
            let next = |l: &[String], i: usize| Some((curve(&l[i])?, curve(&l[(i + 1) % l.len()])?));
            let long = |l: &Vec<String>| {
                l.len() > 1 && (0..l.len()).any(|i| next(l, i).is_some_and(|(a, b)| mahito_kernel::goes_on(&a, &b)))
            };
            Some(r.loops.iter().any(long))
        };
        profiles.iter().any(|r| goes_on(r) == Some(true)).then_some(joined)
    }

    /// Whether a number comes to 0 when it is rounded.
    fn is_none(&self, count: &Quantity) -> bool {
        let plain = count.expression.trim().parse().ok();
        let value = || crate::eval::values(self).ok()?.get(&count.name).map(|(n, _)| *n);
        plain.or_else(value).is_some_and(|n| n.round() == 0.0)
    }

    /// The oldest format that says all there is in it.
    pub(crate) fn format(&self) -> u32 {
        let again = |id: &String| self.feature(id).is_some_and(|f| f.what.is_done_again());
        let newest = |what: &What| match what {
            what if what.repeated().iter().any(again) || !what.repeated_parts().is_empty() => true,
            What::Sketch(s) => s.frame.is_some() || s.curves.iter().any(|c| c.turned || c.face.is_some()),
            What::Datum(_) | What::Along(_) => true,
            What::Extrude(e) => e.is_late(),
            What::Revolve(r) => r.is_late() || constructed(&r.axis),
            What::Mirror(m) => m.combine,
            What::Circular(p) => !p.without.is_empty() || p.impossible || constructed(&p.axis),
            What::Rectangular(p) => {
                let new = |row: &Row| {
                    row.way != Way::Drawn || row.symmetric || constructed(&row.axis) || self.is_none(&row.count)
                };
                !p.without.is_empty() || p.rows().any(new)
            }
            What::Joint(j) => [&j.one, &j.two].iter().any(|end| matches!(end.on, Spot::Point(_))),
            _ => false,
        };
        let of = |f: &Feature| match &f.what {
            What::Sheet(_) => 6,
            what if newest(what)
                || f.elsewhere
                || self.long_sides(what) == Some(true)
                || names_long_sides(what)
                || f.otherwise && !matches!(what, What::Joint(_)) =>
            {
                5
            }
            What::Sketch(s) if s.curves.iter().any(|c| c.fixed || c.shape.is_free()) => 4,
            what if what.participants().is_some() => 3,
            What::Hole(h) if h.thread.is_some() => 2,
            What::Occurrence(o) if o.placed.is_some() || !o.pins.is_empty() => 2,
            _ => 1,
        };
        let touching = if self.touching.is_empty() { 1 } else { 3 };
        // Whatever is not of steel is of one of the materials.
        let made_of = if self.materials.is_empty() { 1 } else { 5 };
        let ruled = if self.rules.is_empty() { 1 } else { 6 };
        let chained = if self.drives_loose_chains() { 5 } else { 1 };
        self.timeline.iter().map(of).max().unwrap_or(1).max(touching).max(made_of).max(ruled).max(chained)
    }

    /// Whether a chain of joints stands elsewhere than up to 0.1.4, or may do so once what is suppressed or fails is
    /// there again. It takes a joint that is driven, and another one or a pin. Then it is so if that was found of one of
    /// its joints (`otherwise`), and taken for granted if a joint or a part of it is suppressed.
    fn drives_loose_chains(&self) -> bool {
        // The chain that each part is in, by its number, and for each how many joints and pinned parts it has, whether it
        // drives and whether it differs.
        let (mut of, mut chains) = (BTreeMap::new(), Vec::new());
        for f in &self.timeline {
            let What::Joint(j) = &f.what else { continue };
            let [Some(one), Some(two)] = [&j.one.occurrence, &j.two.occurrence] else { continue };
            let away = [one, two].iter().any(|id| self.feature(id).is_none_or(|part| part.suppressed));
            let pinned = [one, two].iter().any(|id| self.has_pins(id));
            let mut own = (
                1 + usize::from(pinned),
                j.carries && j.motion != j.motion.at_rest(),
                f.suppressed || f.otherwise || away,
            );
            let met: BTreeSet<usize> = [one, two].into_iter().filter_map(|id| of.get(id).copied()).collect();
            for n in &met {
                let (joints, drives, differs) = chains[*n];
                own = (own.0 + joints, own.1 || drives, own.2 || differs);
                chains[*n] = (0, false, false);
            }
            of.values_mut().filter(|n| met.contains(n)).for_each(|n| *n = chains.len());
            of.extend([(one, chains.len()), (two, chains.len())]);
            chains.push(own);
        }
        chains.into_iter().any(|(joints, drives, differs)| joints > 1 && drives && differs)
    }

    pub fn to_json(&self) -> String {
        // Arithmetic leaves the odd -0.0, which means nothing and shows up in every comparison.
        fn tidy(json: &mut serde_json::Value) {
            match json {
                serde_json::Value::Number(n) if n.as_f64() == Some(0.0) && n.is_f64() => *json = 0.0.into(),
                serde_json::Value::Array(list) => list.iter_mut().for_each(tidy),
                serde_json::Value::Object(map) => map.values_mut().for_each(tidy),
                _ => {}
            }
        }
        let mut json = serde_json::to_value(self).unwrap_or_default();
        tidy(&mut json);
        json["mahito"] = self.format().into();
        if self.materials.is_empty() {
            json.as_object_mut().and_then(|map| map.remove("copies")); // They are all of steel.
        }
        let mut text = serde_json::to_string_pretty(&json).unwrap_or_default();
        text.push('\n');
        text
    }

    /// The next number for a kind of name: `Sketch1`, `Sketch2`, ...
    pub fn count(&mut self, word: &str) -> u32 {
        let n = self.counters.entry(word.to_owned()).or_default();
        *n += 1;
        *n
    }

    /// Adds a feature at the end of the timeline. Returns its id.
    pub(crate) fn append(&mut self, component: &str, mut what: What) -> String {
        let id = format!("f{}", self.count("feature"));
        self.name_quantities(&mut what);
        if let What::Hole(Hole { thread: Some(thread), .. }) = &mut what {
            thread.number = self.count("Thread");
        }
        for _ in 0..what.unseen() {
            self.count("d");
        }
        let (word, counter) = (what.word(), what.counter(component));
        // One that made its component is the first there. What comes after it counts on from that.
        let there = || self.timeline.iter().filter(|f| f.component == component);
        let apart = counter == word && (what.home().is_some() || there().any(|f| f.what.home().is_some()));
        let last = there().filter_map(|f| f.name.strip_prefix(word)?.parse::<u32>().ok()).max().unwrap_or(0);
        let name = match what {
            What::Joint(_) => format!("{word} {}", self.count(&counter)),
            What::Occurrence(_) => String::new(),
            // Of the features it names itself, Fusion only looks whether a sketch's name is taken.
            What::Sketch(_) => {
                let name = format!("{word}{}", self.count(&counter));
                self.free_name(&name, &id, component, &what)
            }
            What::Sheet(_) => format!("{}{}", what.called(), self.count(&counter)),
            _ if apart => format!("{word}{}", last + 1),
            _ => format!("{word}{}", self.count(&counter)),
        };
        self.timeline.push(Feature {
            id: id.clone(),
            name,
            component: component.to_owned(),
            suppressed: false,
            otherwise: false,
            elsewhere: false,
            what,
        });
        id
    }

    /// Names the dimensions that have no name yet, as Fusion would: `d1`, `d2`, ...
    pub fn name_quantities(&mut self, what: &mut What) {
        let names = self.names_in_use();
        let mut next = || {
            loop {
                let name = format!("d{}", self.count("d"));
                if !names.contains(&name) {
                    return name;
                }
            }
        };
        // Fusion uses up six numbers for a sweep. Two of them no dimension has, and three if there is
        // but one distance.
        if let What::Sweep(s) = what
            && s.one.name.is_empty()
        {
            let [one, two, _, _, twist, taper] = [(); 6].map(|()| next());
            (s.twist.name, s.taper.name) = (twist, taper);
            match &mut s.two {
                Some(q) => (s.one.name, q.name) = (one, two),
                None => s.one.name = if s.against { two } else { one },
            }
        }
        // The count of a second row comes between those of the first, also when there is but one row.
        if let What::Rectangular(Rectangular { one, two: None, .. }) = what
            && one.count.name.is_empty()
        {
            let [count, _, distance] = [(); 3].map(|()| next());
            (one.count.name, one.distance.name) = (count, distance);
        }
        what.visit(&mut |_, _, q| {
            if q.name.is_empty() {
                q.name = next();
            }
        });
    }

    /// What a feature that is to be called `name` ends up with. A sketch only makes way for sketches, a
    /// plane for planes, and axes, points and joints likewise, but any other feature for those as well.
    pub fn free_name(&self, name: &str, id: &str, component: &str, what: &What) -> String {
        let avoids = |other: &What| match what {
            What::Sketch(_) => matches!(other, What::Sketch(_)),
            What::Plane(_) | What::Datum(_) => other.word() == what.word(),
            What::Joint(_) => matches!(other, What::Joint(_)),
            What::Occurrence(_) => false,
            _ => !matches!(other, What::Occurrence(_)),
        };
        let others = || self.timeline.iter().filter(|f| f.id != id && f.component == component && avoids(&f.what));
        numbered(name, |name| others().any(|f| f.name == name))
    }

    /// The same for a component, which makes way for those in the whole design. The root is one of them,
    /// and is called after the document.
    pub fn free_component_name(&self, name: &str, id: &str) -> String {
        let others = || self.components.iter().filter(|c| c.id != ROOT && c.id != id);
        numbered(name, |name| self.name == name || others().any(|c| c.name == name))
    }

    /// The same for a body, among those that are in its component.
    pub fn free_body_name<'a>(&self, name: &str, id: &str, among: impl Iterator<Item = &'a String> + Clone) -> String {
        let others = among.filter(|other| *other != id).filter_map(|other| self.bodies.get(other));
        numbered(name, |name| others.clone().any(|other| other == name))
    }

    /// The name of a feature. A placement is called after its component.
    pub fn feature_name(&self, feature: &Feature) -> String {
        match &feature.what {
            What::Occurrence(o) => self.part_name(o, o.number),
            _ => feature.name.clone(),
        }
    }

    fn part_name(&self, o: &Occurrence, number: u32) -> String {
        format!("{}:{number}", self.component(&o.places).map_or("?", |c| &c.name))
    }

    /// The occurrence that this is, or that it is a copy of by a pattern.
    pub fn occurrence(&self, id: &str) -> Option<&Occurrence> {
        match &self.feature(id.split(':').nth(1).unwrap_or(id))?.what {
            What::Occurrence(o) => Some(o),
            _ => None,
        }
    }

    pub fn occurrence_name(&self, id: &str) -> Option<String> {
        let o = self.occurrence(id)?;
        Some(self.part_name(o, self.numbers.get(id).copied().unwrap_or(o.number)))
    }

    /// The number for one more occurrence of a component. One that went leaves a gap.
    pub fn next_number(&self, component: &str) -> u32 {
        let own = self.timeline.iter().filter_map(|f| match &f.what {
            What::Occurrence(o) if o.places == component => Some(o.number),
            _ => None,
        });
        let copies = self.numbers.iter().filter(|(id, _)| self.occurrence(id).is_some_and(|o| o.places == component));
        own.chain(copies.map(|(_, n)| *n)).max().unwrap_or(0) + 1
    }

    pub fn feature(&self, id: &str) -> Option<&Feature> {
        self.timeline.iter().find(|f| f.id == id)
    }

    /// Whether where a sketch on this plane lies depends on what was there before, so that it has to be held.
    pub fn holds_axes(&self, plane: &PlaneRef) -> bool {
        !matches!(self.base(plane), Base::Origin | Base::Across)
    }

    /// What a plane is parallel to in the end.
    pub fn base(&self, plane: &PlaneRef) -> Base {
        let across = |f: &Feature| matches!(&f.what, What::Datum(Datum { by: By::Across { .. } }));
        if matches!(plane, PlaneRef::Feature(id) if self.feature(id).is_some_and(across)) {
            return Base::Across;
        }
        let mut plane = plane;
        // As many steps as there are features: a file could have two that are made from each other.
        for _ in 0..=self.timeline.len() {
            match plane {
                PlaneRef::Origin(_) => return Base::Origin,
                PlaneRef::Face(_) => return Base::Face,
                PlaneRef::Feature(id) => match self.feature(id).map(|f| &f.what) {
                    Some(What::Plane(p)) => plane = &p.from,
                    _ => return Base::Datum,
                },
            }
        }
        Base::Datum
    }

    pub fn feature_mut(&mut self, id: &str) -> Option<&mut Feature> {
        self.timeline.iter_mut().find(|f| f.id == id)
    }

    /// Under which key `splits` has what a feature left of a body, the how manieth time.
    pub(crate) fn split_key(by: &str, body: &str, time: usize) -> String {
        format!("{by} {body} {time}")
    }

    /// Every time that a feature cut a body apart.
    pub(crate) fn apart(&self) -> impl Iterator<Item = Split<'_>> {
        self.splits.iter().filter_map(|(key, pieces)| {
            let mut words = key.split(' ');
            Some(Split { key, by: words.next()?, body: words.next()?, pieces })
        })
    }

    /// The body that a piece was cut off from.
    pub fn cut_from(&self, piece: &str) -> Option<&str> {
        self.apart().find(|split| split.pieces.iter().any(|p| p.body == piece && piece != split.body)).map(|s| s.body)
    }

    /// What every piece was cut from.
    pub(crate) fn origins(&self) -> Origins<'_> {
        Origins(self.apart().flat_map(|split| split.off()).collect())
    }

    /// Takes the copies that a pattern of an older document made one body as bodies of their own. What names a
    /// body of that pattern could then mean another, so it gets an id that no body has.
    pub(crate) fn part(&mut self, pattern: &str) {
        let made = format!("{pattern}:");
        let pieces: Vec<&str> =
            self.apart().filter(|s| s.by == pattern).flat_map(|s| s.off().map(|(piece, _)| piece)).collect();
        let whole = |id: &&String| id.starts_with(&made) && !id.ends_with(PARTED) && !pieces.contains(&id.as_str());
        let gone: Vec<String> = self.bodies.keys().filter(whole).cloned().collect();
        let part = |id: &mut String| {
            if gone.contains(id) {
                id.push_str(PARTED);
            }
        };
        let splits = std::mem::take(&mut self.splits).into_iter().map(|(key, mut pieces)| {
            let mut words: Vec<String> = key.split(' ').map(str::to_owned).collect();
            words.iter_mut().for_each(part);
            pieces.iter_mut().for_each(|p| std::iter::once(&mut p.body).chain(&mut p.from).for_each(part));
            (words.join(" "), pieces)
        });
        self.splits = splits.collect();
        self.timeline.iter_mut().flat_map(|f| f.what.bodies_mut()).for_each(part);
        for id in &gone {
            let name = self.bodies[id].clone();
            self.bodies.insert(format!("{id}{PARTED}"), name);
        }
        self.touching.insert(pattern.to_owned());
    }

    /// The name of the body that a body was, or was cut from, if that was several copies that touch.
    pub(crate) fn parted(&self, id: &str) -> Option<&String> {
        let id = if id.ends_with(PARTED) { id } else { self.origins().of(id).find(|at| at.ends_with(PARTED))? };
        self.bodies.get(id)
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.timeline.iter().position(|f| f.id == id)
    }

    fn has_pins(&self, occurrence: &str) -> bool {
        matches!(self.feature(occurrence).map(|f| &f.what), Some(What::Occurrence(o)) if !o.pins.is_empty())
    }

    /// Whether an occurrence is pinned by the time there are so many features.
    pub fn pinned(&self, occurrence: &str, count: usize) -> bool {
        let Some(What::Occurrence(o)) = self.feature(occurrence).map(|f| &f.what) else { return false };
        let there = o.pins.iter().filter_map(|pin| Some((self.position(&pin.after)?, pin.on)));
        there.filter(|(at, _)| *at < count).max().is_some_and(|(_, on)| on)
    }

    /// Whether a feature is a joint, and its first part is pinned by then.
    pub fn first_is_pinned(&self, i: usize) -> bool {
        let What::Joint(Joint { one, .. }) = &self.timeline[i].what else { return false };
        one.occurrence.as_ref().is_some_and(|first| self.pinned(first, i))
    }

    /// Pins an occurrence or lets it go when there are so many features, until that changes again.
    pub fn pin(&mut self, occurrence: &str, count: usize, on: bool) {
        let Some(at) = self.position(occurrence).map(|own| own.max(count.saturating_sub(1))) else { return };
        let Some(after) = self.timeline.get(at).map(|f| f.id.clone()) else { return };
        let was = self.pinned(occurrence, at);
        let Some(What::Occurrence(o)) = self.feature(occurrence).map(|f| &f.what) else { return };
        let (mut pins, place) = (o.pins.clone(), |pin: &Pin| self.position(&pin.after));
        pins.retain(|pin| pin.after != after);
        if was != on {
            // In a document that is still being read, the feature can be one that comes later.
            let later = pins.iter().position(|pin| place(pin).is_none_or(|p| p > at)).unwrap_or(pins.len());
            pins.insert(later, Pin { after, on });
        }
        if let Some(What::Occurrence(o)) = self.feature_mut(occurrence).map(|f| &mut f.what) {
            o.pins = pins;
        }
    }

    /// Has what was pinned or let go after a feature that goes come after the one before it: the last of so many.
    pub(crate) fn pin_without(&mut self, gone: &str, count: usize) {
        for i in 0..self.timeline.len() {
            let Feature { id, what: What::Occurrence(o), .. } = &mut self.timeline[i] else { continue };
            if let Some(pin) = o.pins.iter().position(|pin| pin.after == gone) {
                let (id, on) = (id.clone(), o.pins.remove(pin).on);
                self.pin(&id, count, on);
            }
        }
    }

    pub fn component(&self, id: &str) -> Option<&Component> {
        self.components.iter().find(|c| c.id == id)
    }

    pub fn sketch(&self, id: &str) -> Option<&Sketch> {
        match &self.feature(id)?.what {
            What::Sketch(s) => Some(s),
            _ => None,
        }
    }

    pub fn sketch_mut(&mut self, id: &str) -> Option<&mut Sketch> {
        match &mut self.feature_mut(id)?.what {
            What::Sketch(s) => Some(s),
            _ => None,
        }
    }

    /// Every dimension of every feature: the feature, what it is for, its kind and the quantity.
    pub fn quantities(&self) -> Vec<(&Feature, &'static str, Kind, &Quantity)> {
        let mut out = Vec::new();
        for feature in &self.timeline {
            feature.what.each(&mut |role, kind, q| out.push((feature, role, kind, q)));
        }
        out
    }

    pub fn names_in_use(&self) -> Vec<String> {
        self.parameters
            .iter()
            .map(|p| p.name.clone())
            .chain(self.quantities().into_iter().map(|(_, _, _, q)| q.name.clone()))
            .collect()
    }

    /// Gives a parameter another name, everywhere it is used.
    pub fn rename_parameter(&mut self, from: &str, to: &str) -> Result<(), String> {
        if let Some(problem) = crate::units::name_problem(to) {
            return Err(problem);
        }
        if self.names_in_use().iter().any(|n| n == to) {
            return Err(format!("There already is a parameter '{to}'."));
        }
        let swap = |text: &mut String| *text = crate::units::renamed(text, from, to);
        for p in &mut self.parameters {
            if p.name == from {
                p.name = to.to_owned();
            }
            swap(&mut p.expression);
        }
        self.rename_in_rules(from, to);
        for f in &mut self.timeline {
            f.what.visit(&mut |_, _, q| {
                if q.name == from {
                    q.name = to.to_owned();
                }
                swap(&mut q.expression);
            });
        }
        Ok(())
    }
}

macro_rules! walk_quantities {
    ($self:expr, $visit:expr, $iter:ident $(, $m:tt)?) => {{
        let visit = $visit;
        match $self {
            What::Sketch(s) => {
                for d in s.dimensions.$iter() {
                    let kind = d.measure.kind();
                    visit("Dimension", kind, & $($m)? d.value);
                }
            }
            What::Plane(p) => visit("AlongDistance", Kind::Length, & $($m)? p.offset),
            What::Datum(d) => match & $($m)? d.by {
                By::Angle { angle, .. } | By::About { angle, .. } | By::Tangent { angle, .. } => visit("RotateAngle", Kind::Angle, angle),
                By::Across { at, .. } | By::Part { at, .. } => visit("PathDistance", Kind::Scalar, at),
                _ => {}
            },
            What::Extrude(e) => {
                match & $($m)? e.start {
                    Some(Start::Offset(offset)) => visit("ProfileOffset", Kind::Length, offset),
                    Some(Start::On(until)) => visit("ProfileOffset", Kind::Length, & $($m)? until.offset),
                    None => {}
                }
                if let Some(Thin { one, two }) = & $($m)? e.thin {
                    visit("Side1WallThickness", Kind::Length, & $($m)? one.thickness);
                    if let Some(two) = two {
                        visit("Side2WallThickness", Kind::Length, & $($m)? two.thickness);
                    }
                }
                match & $($m)? e.extent {
                Extent::Distance { distance, taper } | Extent::Symmetric { distance, taper, .. } => {
                    visit("AlongDistance", Kind::Length, distance);
                    visit("TaperAngle", Kind::Angle, taper);
                }
                Extent::To { until, taper } => {
                    visit("Side1Offset", Kind::Length, & $($m)? until.offset);
                    visit("TaperAngle", Kind::Angle, taper);
                }
                Extent::Sides { one, two } => {
                    match & $($m)? one.end {
                        Far::Distance(distance) => visit("AlongDistance", Kind::Length, distance),
                        Far::To(until) => visit("Side1Offset", Kind::Length, & $($m)? until.offset),
                        Far::All {} => {}
                    }
                    visit("TaperAngle", Kind::Angle, & $($m)? one.taper);
                    match & $($m)? two.end {
                        Far::Distance(distance) => visit("AgainstDistance", Kind::Length, distance),
                        Far::To(until) => visit("Side2Offset", Kind::Length, & $($m)? until.offset),
                        Far::All {} => {}
                    }
                    visit("Side2TaperAngle", Kind::Angle, & $($m)? two.taper);
                }
                Extent::All { .. } => {}
                }
            }
            What::Revolve(r) => {
                visit("AlongAngle", Kind::Angle, & $($m)? r.angle);
                if let Some(against) = & $($m)? r.against {
                    visit("AgainstAngle", Kind::Angle, against);
                }
            }
            What::Sweep(s) => {
                let role = if s.against { "AgainstDistance" } else { "AlongDistance" };
                visit(role, Kind::Scalar, & $($m)? s.one);
                if let Some(two) = & $($m)? s.two {
                    visit("AgainstDistance", Kind::Scalar, two);
                }
                visit("TwistAngle", Kind::Angle, & $($m)? s.twist);
                visit("TaperAngle", Kind::Angle, & $($m)? s.taper);
            }
            What::Loft(l) => {
                for (i, section) in l.sections.$iter().enumerate() {
                    let [heavy, takeoff] =
                        if i == 0 { ["Start Weight", "Start TakeOff Angle"] } else { ["End Weight", "End TakeOff Angle"] };
                    match & $($m)? section.end {
                        Some(EndCondition::Direction { angle, weight }) => {
                            visit(heavy, Kind::Scalar, weight);
                            visit(takeoff, Kind::Angle, angle);
                        }
                        Some(EndCondition::Tangent { weight }) => visit(heavy, Kind::Scalar, weight),
                        None => {}
                    }
                }
            }
            What::Hole(h) => {
                if let Some(depth) = & $($m)? h.depth {
                    visit("HoleDepth", Kind::Length, depth);
                }
                visit("HoleDiameter", Kind::Length, & $($m)? h.diameter);
                visit("TipAngle", Kind::Angle, & $($m)? h.tip);
                match & $($m)? h.head {
                    Some(Head::Counterbore { diameter, depth }) => {
                        visit("CBDepth", Kind::Length, depth);
                        visit("CBDiameter", Kind::Length, diameter);
                    }
                    Some(Head::Countersink { diameter, angle }) => {
                        visit("CSDiameter", Kind::Length, diameter);
                        visit("CSAngle", Kind::Angle, angle);
                    }
                    None => {}
                }
                if let Some(Thread { reach: Some(reach), .. }) = & $($m)? h.thread {
                    visit("ThreadOffset", Kind::Length, & $($m)? reach.offset);
                    visit("ThreadDepth", Kind::Length, & $($m)? reach.length);
                }
            }
            What::Thread(t) => {
                if let Some(reach) = & $($m)? t.thread.reach {
                    visit("ThreadOffset", Kind::Length, & $($m)? reach.offset);
                    visit("ThreadLength", Kind::Length, & $($m)? reach.length);
                }
            }
            What::Fillet(Fillet { sets }) => {
                for set in sets.$iter() {
                    visit("Radius", Kind::Length, & $($m)? set.size);
                }
            }
            What::Chamfer(Chamfer { sets }) => {
                for set in sets.$iter() {
                    visit("Distance", Kind::Length, & $($m)? set.size);
                    if let Some(second) = & $($m)? set.second {
                        visit("Distance2", Kind::Length, second);
                    }
                }
            }
            What::Shell(s) => visit("Thickness", Kind::Length, & $($m)? s.thickness),
            What::Rectangular(p) => {
                visit("countU", Kind::Scalar, & $($m)? p.one.count);
                if let Some(two) = & $($m)? p.two {
                    visit("CountV", Kind::Scalar, & $($m)? two.count);
                }
                visit("uSpaceDistance", Kind::Length, & $($m)? p.one.distance);
                if let Some(two) = & $($m)? p.two {
                    visit("vSpaceDistance", Kind::Length, & $($m)? two.distance);
                }
            }
            What::Circular(p) => {
                visit("countU", Kind::Scalar, & $($m)? p.count);
                visit("TotalAngle", Kind::Angle, & $($m)? p.angle);
            }
            What::Along(p) => {
                visit("countU", Kind::Scalar, & $($m)? p.count);
                visit("PathPatternDelta", Kind::Length, & $($m)? p.distance);
            }
            What::Joint(j) => {
                visit("Offset", Kind::Length, & $($m)? j.offset);
                visit("Angle", Kind::Angle, & $($m)? j.angle);
            }
            What::Sheet(s) => s.$iter(visit),
            What::Combine(_) | What::Mirror(_) | What::Occurrence(_) => {}
        }
    }};
}

impl What {
    /// Shows each dimension to `visit`, with its role and kind, to be read or changed.
    pub fn visit(&mut self, visit: &mut dyn FnMut(&'static str, Kind, &mut Quantity)) {
        walk_quantities!(self, visit, iter_mut, mut);
    }

    /// The same, by references that outlive the call.
    pub fn each<'a>(&'a self, visit: &mut dyn FnMut(&'static str, Kind, &'a Quantity)) {
        walk_quantities!(self, visit, iter);
    }
}

#[cfg(test)]
mod tests {
    /// A document that is read and written again must not move, not even in the last digit. That
    /// takes a feature of `serde_json` which is off unless asked for, in the workspace's manifest.
    #[test]
    fn numbers_survive_a_file() {
        for number in ["1.9942988644252977", "0.9585660863272216", "3.1415926535899286"] {
            assert_eq!(serde_json::from_str::<f64>(number).unwrap().to_string(), number);
        }
    }
}
