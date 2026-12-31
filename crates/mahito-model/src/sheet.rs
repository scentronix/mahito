//! Sheet metal in the document: the rules that say how thick a sheet is and how it bends, and the
//! features that make parts of it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::doc::{Component, Document, EdgeRef, FaceRef, Feature, ProfileRef, Quantity, What};
use crate::eval::{Model, ModelError, made_by};
use crate::units::{Kind, Units, evaluate, names, renamed};

/// How sheets are made: Fusion's sheet metal rule. The texts are expressions, in which `Thickness` is
/// the rule's own, and bare numbers are millimetres whatever the document's unit is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub thickness: String,
    /// Where in the thickness a bend keeps its length: 0 on the inside, 1 on the outside.
    pub k: f64,
    /// Inside a bend.
    pub radius: String,
    /// Between two flanges.
    pub gap: String,
    pub relief: Relief,
    pub two: TwoBends,
    pub three: ThreeBends,
}

/// The slot beside a bend that does not go to the end of its edge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relief {
    pub shape: ReliefShape,
    pub width: String,
    pub depth: String,
    /// What is left beside the slot goes too if it is at most this wide.
    pub remnant: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReliefShape {
    Straight,
    Tear,
    Round,
}

/// What is cut out where two bends meet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TwoBends {
    pub shape: TwoBendShape,
    pub size: String,
    pub placement: Placement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TwoBendShape {
    Round,
    Square,
    Tear,
    Trim,
    Linear,
    Arc,
    Laser,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Placement {
    None,
    Intersection,
    Tangent,
    Vertex,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreeBends {
    pub shape: ThreeBendShape,
    pub radius: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreeBendShape {
    None,
    Intersection,
    Full,
    Radius,
}

/// One of a rule's lengths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    Thickness,
    Radius,
    Gap,
    ReliefWidth,
    ReliefDepth,
    Remnant,
    TwoSize,
    ThreeRadius,
}

impl Length {
    /// The thickness first, because the others are told by it.
    pub const ALL: [Length; 8] = [
        Length::Thickness,
        Length::Radius,
        Length::Gap,
        Length::ReliefWidth,
        Length::ReliefDepth,
        Length::Remnant,
        Length::TwoSize,
        Length::ThreeRadius,
    ];

    /// What a person calls it.
    pub fn word(self) -> &'static str {
        match self {
            Length::Thickness => "thickness",
            Length::Radius => "bend radius",
            Length::Gap => "gap",
            Length::ReliefWidth => "relief width",
            Length::ReliefDepth => "relief depth",
            Length::Remnant => "relief remnant",
            Length::TwoSize => "size of the relief of two bends",
            Length::ThreeRadius => "radius of the relief of three bends",
        }
    }
}

/// The name of the thickness in a rule's own expressions.
pub const THICKNESS: &str = "Thickness";

impl Rule {
    /// The rule of the library that a new sheet metal component gets a copy of in a metric design.
    pub fn library() -> Rule {
        let own = |text: &str| text.to_owned();
        Rule {
            id: String::new(),
            name: own("Steel (mm)"),
            thickness: own("2.50 mm"),
            k: 0.44,
            radius: own(THICKNESS),
            gap: own(THICKNESS),
            relief: Relief {
                shape: ReliefShape::Straight,
                width: own(THICKNESS),
                depth: own("Thickness * 0.5"),
                remnant: own("Thickness * 2.0"),
            },
            two: TwoBends { shape: TwoBendShape::Trim, size: own("Thickness * 4.0"), placement: Placement::None },
            three: ThreeBends { shape: ThreeBendShape::Radius, radius: own(THICKNESS) },
        }
    }

    /// The rule that any other component gets with its first flange.
    pub fn plain() -> Rule {
        let mut rule = Rule { name: "Steel".into(), thickness: "2.5mm".into(), ..Rule::library() };
        rule.relief.remnant = "Thickness * 2".into();
        rule.two.size = "Thickness * 4".into();
        rule.two.shape = TwoBendShape::Round;
        rule.two.placement = Placement::Intersection;
        rule
    }

    pub fn text(&self, of: Length) -> &String {
        match of {
            Length::Thickness => &self.thickness,
            Length::Radius => &self.radius,
            Length::Gap => &self.gap,
            Length::ReliefWidth => &self.relief.width,
            Length::ReliefDepth => &self.relief.depth,
            Length::Remnant => &self.relief.remnant,
            Length::TwoSize => &self.two.size,
            Length::ThreeRadius => &self.three.radius,
        }
    }

    pub fn text_mut(&mut self, of: Length) -> &mut String {
        match of {
            Length::Thickness => &mut self.thickness,
            Length::Radius => &mut self.radius,
            Length::Gap => &mut self.gap,
            Length::ReliefWidth => &mut self.relief.width,
            Length::ReliefDepth => &mut self.relief.depth,
            Length::Remnant => &mut self.relief.remnant,
            Length::TwoSize => &mut self.two.size,
            Length::ThreeRadius => &mut self.three.radius,
        }
    }

    /// What a length of it has among the values of a document. No parameter can have such a name.
    pub(crate) fn key(&self, of: Length) -> String {
        format!("{} {}", self.id, of.word())
    }

    /// Works out one of its lengths. `known` has the parameters, and `thickness` its own.
    fn length(
        &self,
        of: Length,
        thickness: Option<f64>,
        known: &BTreeMap<String, (f64, Kind)>,
    ) -> Result<f64, ModelError> {
        let bad = |why: String| {
            ModelError::new(
                "BAD_EXPRESSION",
                format!("The {} of the sheet metal rule '{}': {why}", of.word(), self.name),
            )
        };
        let value = evaluate(self.text(of), Kind::Length, Units::Millimetres, &mut |name| match (name, thickness) {
            (THICKNESS, Some(t)) => Ok((t, Kind::Length)),
            _ => known.get(name).copied().ok_or_else(|| format!("There is no parameter '{name}'.")),
        });
        let value = value.map_err(bad)?;
        if value > 1e-6 { Ok(value) } else { Err(bad("It has to be above zero.".into())) }
    }

    /// One of its lengths with the parameters of a model, whether or not it is a rule of that.
    pub fn worked_out(&self, of: Length, model: &Model) -> Result<f64, ModelError> {
        let thickness = self.length(Length::Thickness, None, &model.values)?;
        if of == Length::Thickness { Ok(thickness) } else { self.length(of, Some(thickness), &model.values) }
    }

    /// The parameters in its expressions. `Thickness` is one only for the thickness itself.
    fn names(&self) -> Vec<String> {
        let own =
            |of: Length| names(self.text(of)).into_iter().filter(move |n| of == Length::Thickness || n != THICKNESS);
        Length::ALL.into_iter().flat_map(own).collect()
    }
}

/// A sheet metal feature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "makes", rename_all = "lowercase")]
pub enum Sheet {
    Base(Base),
    Edge(EdgeFlange),
    Contour(Contour),
    Hem(Hem),
    Unfold(Unfold),
    Refold(Refold),
}

/// A flat sheet with the outline of a profile: the first of a part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Base {
    pub profiles: Vec<ProfileRef>,
    pub side: Side,
}

/// Where the thickness goes, from the plane of the sketch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    One,
    Two,
    Centre,
}

impl Side {
    /// From where to where a sheet this thick goes, along the direction of side one.
    pub fn of(self, thickness: f64) -> (f64, f64) {
        match self {
            Side::One => (0.0, thickness),
            Side::Two => (-thickness, 0.0),
            Side::Centre => (-0.5 * thickness, 0.5 * thickness),
        }
    }
}

/// Walls along the edges of a sheet, each with a bend between.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeFlange {
    pub edges: Vec<FlangeEdge>,
    /// The height of the wall, from where `datum` says.
    pub distance: Quantity,
    /// How far it is bent. Below zero it goes to the other side.
    pub angle: Quantity,
    pub position: BendPosition,
    pub datum: HeightDatum,
    /// Whether it goes to the side away from the edge that was picked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flipped: bool,
    /// Whether walls that meet in a corner reach for each other.
    pub mitred: bool,
    /// The radius of its bends, if that is not the rule's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<Quantity>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlangeEdge {
    pub edge: EdgeRef,
    pub width: Width,
}

/// How much of its edge a flange takes. The first of two lengths is at the start of the edge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Width {
    Full,
    /// To each side of the middle.
    Symmetric(Quantity),
    /// From the middle.
    Sides([Quantity; 2]),
    /// How far it goes past the ends of the edge. Below zero it stays short of them.
    Offsets([Quantity; 2]),
}

/// Where a bend begins, from the side of the plate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BendPosition {
    /// The wall's outer face would meet the bottom in line with the side.
    Outside,
    /// The same of its inner face.
    Inside,
    /// At the side.
    Start,
    /// The bend stays within the side.
    Tangent,
}

/// What the height of a wall is measured from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeightDatum {
    Inner,
    Outer,
    Tangent,
}

/// A sheet along open lines, with a bend at every corner between two of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contour {
    pub sketch: String,
    /// One after the other.
    pub curves: Vec<String>,
    /// Where the thickness goes: side one is to the right of the lines, seen against the normal of the sketch.
    pub side: Side,
    pub reach: Reach,
    /// The radius of its bends, if that is not the rule's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<Quantity>,
}

/// How far a contour flange goes from its sketch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reach {
    /// Along the normal of the sketch, or below zero the other way.
    One(Quantity),
    /// As far to each side.
    Symmetric(Quantity),
    /// Along the normal, and against it.
    Sides([Quantity; 2]),
}

/// An edge of a sheet that is folded back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hem {
    pub edge: EdgeRef,
    pub shape: HemShape,
    pub position: BendPosition,
    /// Whether it goes to the side away from the edge that was picked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flipped: bool,
}

/// The lengths run from the outermost point of a hem back to its tip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HemShape {
    Flat { length: Quantity },
    Open { length: Quantity, gap: Quantity },
    Rolled { radius: Quantity, angle: Quantity },
    Teardrop { radius: Quantity, length: Quantity, gap: Quantity },
    Rope { length: Quantity, gap: Quantity, radius: Quantity },
    Double { gap: Quantity, length: Quantity, setback: Quantity },
}

/// Bends rolled out into the plane of a sheet, for the features after it to be made there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unfold {
    /// A face of the sheet that stays where it is.
    pub still: FaceRef,
    /// A face of each bend. Missing: all the bends there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bends: Option<Vec<FaceRef>>,
}

/// What was rolled out bent again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refold {
    pub unfold: String,
}

macro_rules! walk {
    ($self:expr, $visit:expr, $iter:ident $(, $m:tt)?) => {
        match $self {
            Sheet::Base(_) | Sheet::Unfold(_) | Sheet::Refold(_) => {}
            Sheet::Edge(EdgeFlange { edges, distance, angle, radius, .. }) => {
                for edge in edges.$iter() {
                    match & $($m)? edge.width {
                        Width::Full => {}
                        Width::Symmetric(width) => $visit("EdgeWidth", Kind::Length, width),
                        Width::Sides([one, two]) => {
                            $visit("EdgeWidth_1", Kind::Length, one);
                            $visit("EdgeWidth_2", Kind::Length, two);
                        }
                        Width::Offsets([one, two]) => {
                            $visit("EdgeOffset_1", Kind::Length, one);
                            $visit("EdgeOffset_2", Kind::Length, two);
                        }
                    }
                }
                $visit("FlangeHeight", Kind::Length, distance);
                $visit("FlangeAngle", Kind::Angle, angle);
                if let Some(radius) = radius {
                    $visit("BendRadius", Kind::Length, radius);
                }
            }
            Sheet::Contour(Contour { reach, radius, .. }) => {
                match reach {
                    Reach::One(d) | Reach::Symmetric(d) => $visit("AlongDistance", Kind::Length, d),
                    Reach::Sides([one, two]) => {
                        $visit("AlongDistance", Kind::Length, one);
                        $visit("AgainstDistance", Kind::Length, two);
                    }
                }
                if let Some(radius) = radius {
                    $visit("BendRadius", Kind::Length, radius);
                }
            }
            Sheet::Hem(Hem { shape, .. }) => match shape {
                HemShape::Flat { length } => $visit("HemLength", Kind::Length, length),
                HemShape::Open { gap, length } => {
                    $visit("HemGap", Kind::Length, gap);
                    $visit("HemLength", Kind::Length, length);
                }
                HemShape::Rolled { radius, angle } => {
                    $visit("HemAngle", Kind::Angle, angle);
                    $visit("HemRadius", Kind::Length, radius);
                }
                HemShape::Teardrop { radius, gap, length } => {
                    $visit("HemLength", Kind::Length, length);
                    $visit("HemGap", Kind::Length, gap);
                    $visit("HemRadius", Kind::Length, radius);
                }
                HemShape::Rope { gap, length, radius } => {
                    $visit("HemGap", Kind::Length, gap);
                    $visit("HemRadius", Kind::Length, radius);
                    $visit("HemLength", Kind::Length, length);
                }
                HemShape::Double { gap, length, setback } => {
                    $visit("HemGap", Kind::Length, gap);
                    $visit("HemLength", Kind::Length, length);
                    $visit("HemSetback", Kind::Length, setback);
                }
            },
        }
    };
}

impl Sheet {
    /// The kind of feature it is to a person and to a collection.
    pub fn word(&self) -> &'static str {
        match self {
            Sheet::Base(_) | Sheet::Edge(_) | Sheet::Contour(_) => "Flange",
            Sheet::Hem(_) => "Hem",
            Sheet::Unfold(_) => "Unfold",
            Sheet::Refold(_) => "Refold",
        }
    }

    /// What its default name begins with. They are all numbered together.
    pub fn called(&self) -> &'static str {
        match self {
            Sheet::Base(_) => "BaseFlange",
            Sheet::Edge(_) => "EdgeFlange",
            Sheet::Contour(_) => "ContourFlange",
            Sheet::Hem(_) => "Hem",
            Sheet::Unfold(_) => "Unfold",
            Sheet::Refold(_) => "Refold",
        }
    }

    /// Whether it adds sheet to a part.
    pub fn is_flange(&self) -> bool {
        !matches!(self, Sheet::Unfold(_) | Sheet::Refold(_))
    }

    /// The profiles it is made from.
    pub fn profiles(&self) -> &[ProfileRef] {
        match self {
            Sheet::Base(base) => &base.profiles,
            _ => &[],
        }
    }

    /// Whether it is made from something in a sketch.
    pub fn is_from(&self, sketch: &str) -> bool {
        match self {
            Sheet::Contour(contour) => contour.sketch == sketch,
            _ => self.profiles().iter().any(|p| p.sketch == sketch),
        }
    }

    /// Shows each dimension to `visit`, with its role and kind, to be changed.
    pub(crate) fn iter_mut(&mut self, visit: &mut dyn FnMut(&'static str, Kind, &mut Quantity)) {
        walk!(self, visit, iter_mut, mut);
    }

    /// The same to be read.
    pub fn iter<'a>(&'a self, visit: &mut dyn FnMut(&'static str, Kind, &'a Quantity)) {
        walk!(self, visit, iter);
    }
}

impl Document {
    /// Whether a flange made the face with this label. Which axes Fusion gives a sketch on one was not measured.
    pub fn is_of_sheet(&self, label: &str) -> bool {
        self.timeline.iter().any(|f| matches!(f.what, What::Sheet(_)) && made_by(&f.id, label))
    }

    /// Whether how Fusion lays a sketch on the face with this label was measured. It was not where a flange cuts into
    /// the sheet it is on.
    pub fn knows_sketches_on(&self, label: &str) -> bool {
        let part = label.split_once(':').map_or("", |(_, part)| part);
        !self.is_of_sheet(label) || !["relief.", "notch.", "back", "beside."].iter().any(|cut| part.starts_with(cut))
    }

    /// Whether the face with this label is one of the two sides of a sheet, and not an edge of it.
    pub fn is_side_of_sheet(&self, label: &str) -> bool {
        let own = label.split('#').next().unwrap_or(label);
        let Some(What::Sheet(made)) = own.split_once(':').and_then(|(id, _)| self.feature(id)).map(|f| &f.what) else {
            return false;
        };
        let sides = match made {
            Sheet::Base(_) => ["start", "end"],
            Sheet::Contour(_) => ["left", "right"],
            _ => ["in", "out"],
        };
        sides.contains(&own.rsplit(':').next().unwrap_or_default())
    }

    /// The sheet metal rule of a component, if it has one.
    pub fn rule(&self, component: &str) -> Option<&Rule> {
        let id = self.component(component)?.rule.as_ref()?;
        self.rules.iter().find(|rule| rule.id == *id)
    }

    pub fn rule_mut(&mut self, id: &str) -> Option<&mut Rule> {
        self.rules.iter_mut().find(|rule| rule.id == id)
    }

    /// Gives the design a rule of its own. Returns its id.
    pub fn add_rule(&mut self, rule: Rule) -> String {
        let id = format!("r{}", self.count("rule"));
        self.rules.push(Rule { id: id.clone(), ..rule });
        id
    }

    /// The rules that a component goes by.
    pub fn rules_in_use(&self) -> impl Iterator<Item = &Rule> {
        self.rules.iter().filter(|rule| self.components.iter().any(|c| c.rule.as_ref() == Some(&rule.id)))
    }

    /// Has a component go by a rule.
    pub fn follow_rule(&mut self, component: &str, rule: &str) {
        if let Some(c) = self.components.iter_mut().find(|c| c.id == component) {
            c.rule = Some(rule.to_owned());
        }
    }

    /// The first feature that goes by a rule, or the end of the timeline.
    pub fn first_by_rule(&self, rule: &str) -> usize {
        let follows = |c: &Component| c.rule.as_deref() == Some(rule);
        let mine = |f: &Feature| matches!(f.what, What::Sheet(_)) && self.component(&f.component).is_some_and(follows);
        self.timeline.iter().position(mine).unwrap_or(self.timeline.len())
    }

    /// The first feature that goes by a rule which one of these parameters is in.
    pub(crate) fn first_by_rules_of(&self, parameters: &[String]) -> usize {
        let uses = |rule: &&Rule| rule.names().iter().any(|name| parameters.contains(name));
        let first = self.rules.iter().filter(uses).map(|rule| self.first_by_rule(&rule.id)).min();
        first.unwrap_or(self.timeline.len())
    }

    /// The rules that name a parameter.
    pub fn rules_with(&self, parameter: &str) -> Vec<&Rule> {
        self.rules.iter().filter(|rule| rule.names().iter().any(|name| name == parameter)).collect()
    }

    pub(crate) fn rename_in_rules(&mut self, from: &str, to: &str) {
        for rule in &mut self.rules {
            for of in Length::ALL {
                if of == Length::Thickness || from != THICKNESS {
                    let text = rule.text_mut(of);
                    *text = renamed(text, from, to);
                }
            }
        }
    }

    /// Adds every length of every rule to the values of the parameters.
    pub(crate) fn rule_values(&self, values: &mut BTreeMap<String, (f64, Kind)>) -> Result<(), ModelError> {
        for rule in &self.rules {
            let mut thickness = None;
            for of in Length::ALL {
                let value = rule.length(of, thickness, values)?;
                thickness = thickness.or(Some(value));
                values.insert(rule.key(of), (value, Kind::Length));
            }
        }
        Ok(())
    }
}
