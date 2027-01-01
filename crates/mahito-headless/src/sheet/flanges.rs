//! The features of sheet metal: what they are made from, before and after they are added.

use mahito_model::doc::{EdgeRef, Quantity, What};
use mahito_model::sheet::{
    Base, BendPosition, Contour, EdgeFlange, FlangeEdge, HeightDatum, Reach, Sheet, Side, Width,
};
use mahito_model::units::Kind;
use mahito_script::{Failure, Value};

use super::{Thing, hems, number, picked};
use crate::features::plain;
use crate::{Args, Got, List, Obj, State, ValueIn, needs_fusion};

const SIDES: [Side; 3] = [Side::One, Side::Two, Side::Centre];
pub(super) const POSITIONS: [Option<BendPosition>; 5] = [
    None,
    Some(BendPosition::Outside),
    Some(BendPosition::Inside),
    Some(BendPosition::Start),
    Some(BendPosition::Tangent),
];
const DATUMS: [HeightDatum; 3] = [HeightDatum::Inner, HeightDatum::Outer, HeightDatum::Tangent];
/// `NewBodyFeatureOperation` of `FeatureOperations`.
const NEW_BODY: usize = 3;
/// `DistanceFlangeExtentType` of `FlangeExtentTypes`.
const DISTANCE: f64 = 0.0;

/// What a feature of sheet metal is to be made from, until it is added.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Input {
    pub component: String,
    /// Nothing for a hem that was not told yet which one it is.
    pub sheet: Option<Sheet>,
}

impl Input {
    pub fn class(&self) -> &'static str {
        match self.sheet {
            Some(Sheet::Base(_)) => "fusion.BaseFlangeInput",
            Some(Sheet::Edge(_)) => "fusion.EdgeFlangeInput",
            Some(Sheet::Contour(_)) => "fusion.ContourFlangeInput",
            Some(Sheet::Hem(_)) | None => "fusion.HemFeatureInput",
            Some(Sheet::Unfold(_)) => "fusion.UnfoldFeatureInput",
            Some(Sheet::Refold(_)) => "fusion.RefoldFeatureInput",
        }
    }
}

/// Whose definition something is part of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Of {
    Input(u32),
    Feature(String),
}

impl Of {
    /// Whether it is of an input, and can still be changed without a parameter.
    pub(super) fn is_input(&self) -> bool {
        matches!(self, Of::Input(_))
    }
}

/// The class of the definition a feature has, and its number in `FlangeFeatureDefinitionTypes` or `HemFeatureDefinitionTypes`.
fn definition(sheet: &Sheet) -> (&'static str, f64) {
    match sheet {
        Sheet::Edge(_) => ("fusion.EdgeFlangeFeatureDefinition", 1.0),
        Sheet::Base(_) => ("fusion.BaseFlangeFeatureDefinition", 2.0),
        Sheet::Contour(_) => ("fusion.ContourFlangeFeatureDefinition", 3.0),
        Sheet::Hem(hem) => hems::definition(hem),
        // These have none: they tell it themselves.
        Sheet::Unfold(_) | Sheet::Refold(_) => ("", 0.0),
    }
}

/// The number of a direction in `FlangeDirections`.
fn direction(reach: &Reach) -> f64 {
    match reach {
        Reach::One(_) => 0.0,
        Reach::Sides(_) => 1.0,
        Reach::Symmetric(_) => 2.0,
    }
}

/// The class of the definition of an edge, and its number in `FlangeWidthTypes`.
fn edge_definition(width: &Width) -> (&'static str, f64) {
    match width {
        Width::Full => ("fusion.FullLengthFlangeEdgeDefinition", 0.0),
        Width::Symmetric(_) => ("fusion.SymmetricFlangeEdgeDefinition", 1.0),
        Width::Sides(_) => ("fusion.TwoSidedFlangeEdgeDefinition", 2.0),
        Width::Offsets(_) => ("fusion.TwoOffsetsFlangeEdgeDefinition", 3.0),
    }
}

/// Where a bend begins, by the argument that says so.
pub(super) fn position(args: &Args, i: usize) -> Got<BendPosition> {
    picked(args, i, &POSITIONS, "BendPositionTypes")?.ok_or_else(|| {
        needs_fusion("The bend position of older versions of Fusion")
            .hint("Use another of adsk.fusion.BendPositionTypes: StartEdge, TangentToSide, or for a flange Inside or Outside.")
    })
}

fn added() -> Failure {
    Failure::new("MODEL_ERROR", "A flange that was added keeps its edges and its override.")
        .hint("Its lengths and angles are parameters: `definition.distance.expression = \"20 mm\"`. For the rest, delete it and add another.")
}

fn no_edge() -> Failure {
    Failure::new("LOST_REFERENCE", "That edge is no longer in the flange.")
}

impl State {
    fn sheet_of(&self, of: &Of) -> Got<Sheet> {
        let sheet = match of {
            Of::Input(handle) => match self.at(*handle)? {
                Obj::SheetInput(input) => input.sheet.clone(),
                _ => None,
            },
            Of::Feature(id) => match self.model.doc.feature(id).map(|f| &f.what) {
                Some(What::Sheet(sheet)) => Some(sheet.clone()),
                _ => None,
            },
        };
        sheet.ok_or_else(|| Failure::new("LOST_REFERENCE", "The flange is no longer in the design."))
    }

    /// Changes what an input would make.
    fn reshape(&mut self, of: &Of, change: impl FnOnce(&mut Sheet)) -> Got<()> {
        let Of::Input(handle) = of else { return Err(added()) };
        if let Some(Obj::SheetInput(input)) = self.objects.get_mut(*handle as usize)
            && let Some(sheet) = &mut input.sheet
        {
            change(sheet);
        }
        Ok(())
    }

    pub(super) fn sheet_class(&self, thing: &Thing) -> &'static str {
        match thing {
            Thing::Definition(id) => self
                .sheet_of(&Of::Feature(id.clone()))
                .map_or("fusion.BaseFlangeFeatureDefinition", |s| definition(&s).0),
            Thing::Edges(_) => "fusion.FlangeEdgeDefinitions",
            Thing::Edge(of, i) => match self.sheet_of(of) {
                Ok(Sheet::Edge(EdgeFlange { edges, .. })) => {
                    edge_definition(edges.get(*i).map_or(&Width::Full, |e| &e.width)).0
                }
                _ => "fusion.FullLengthFlangeEdgeDefinition",
            },
            _ => "fusion.BendRadiusOverride",
        }
    }

    /// A length or angle: the parameter a feature has, or what an input was given.
    pub(super) fn told(&mut self, of: &Of, q: &Quantity) -> Value {
        match of {
            Of::Input(_) => self.put(Obj::Value(ValueIn::Text(q.expression.clone()))),
            Of::Feature(_) => self.parameter(q),
        }
    }

    /// What an input or a definition says of the feature.
    pub(crate) fn get_sheet_given(&mut self, of: &Of, prop: &str) -> Got<Option<Value>> {
        let sheet = self.sheet_of(of)?;
        Ok(Some(match (prop, &sheet) {
            ("profiles", _) if !sheet.profiles().is_empty() => self.profile_list(sheet.profiles())?,
            ("orientation", Sheet::Base(base)) => number(&SIDES, &base.side),
            ("operation", Sheet::Base(_) | Sheet::Contour(_)) if of.is_input() => (NEW_BODY as f64).into(),
            ("orientation", Sheet::Contour(c)) => number(&SIDES, &c.side),
            ("profiles", Sheet::Contour(c)) => self.put_all(vec![Obj::OpenProfile {
                sketch: c.sketch.clone(),
                curves: c.curves.clone().into(),
                against: false,
            }]),
            ("direction", Sheet::Contour(c)) => direction(&c.reach).into(),
            (
                "distance",
                Sheet::Contour(Contour { reach: Reach::One(q) | Reach::Symmetric(q) | Reach::Sides([q, _]), .. }),
            ) => self.told(of, q),
            ("distanceTwo", Sheet::Contour(c)) => match &c.reach {
                Reach::Sides([_, q]) => self.told(of, q),
                _ => Value::Null,
            },
            (_, Sheet::Unfold(_) | Sheet::Refold(_)) => return self.get_fold(of, &sheet, prop),
            (_, Sheet::Hem(hem)) => return self.get_hem(of, &sheet, hem, prop),
            ("bendRadiusOverride", Sheet::Edge(_) | Sheet::Contour(_)) => {
                self.put(Obj::Sheet(Thing::Radius(of.clone())))
            }
            (_, Sheet::Edge(f)) => match prop {
                "distance" => self.told(of, &f.distance),
                "angle" => self.told(of, &f.angle),
                "bendPositionType" => number(&POSITIONS, &Some(f.position)),
                "heightDatumType" => number(&DATUMS, &f.datum),
                "isFlipped" => f.flipped.into(),
                "isMiteredCorners" => f.mitred.into(),
                "extentType" => DISTANCE.into(),
                "toEntity" | "toEntityOffset" => Value::Null,
                "edgeDefinitions" => self.put(Obj::Sheet(Thing::Edges(of.clone()))),
                _ => return Ok(None),
            },
            _ => return Ok(None),
        }))
    }

    /// Sets a property of an input.
    pub(crate) fn set_shape(&mut self, handle: u32, input: &Input, prop: &str, args: &Args) -> Got<bool> {
        let Some(mut sheet) = input.sheet.clone() else { return Ok(false) };
        if let Sheet::Unfold(unfold) = &mut sheet {
            let known = self.set_fold(unfold, &input.component, prop, args)?;
            self.reshape(&Of::Input(handle), |it| *it = sheet)?;
            return Ok(known);
        }
        match (prop, &mut sheet) {
            ("profiles", Sheet::Base(base)) => base.profiles = self.profile_refs(args, 0, &input.component)?,
            ("orientation", Sheet::Base(base)) => base.side = picked(args, 0, &SIDES, "FlangeOrientations")?,
            ("profiles", Sheet::Contour(c)) => (c.sketch, c.curves) = self.open_profile(args, 0, &input.component)?,
            ("orientation", Sheet::Contour(c)) => c.side = picked(args, 0, &SIDES, "FlangeOrientations")?,
            (
                "distance",
                Sheet::Contour(Contour { reach: Reach::One(q) | Reach::Symmetric(q) | Reach::Sides([q, _]), .. }),
            ) => {
                *q = self.quantity(args, 0, Kind::Length)?;
            }
            ("distanceTwo", Sheet::Contour(c)) => {
                let Reach::Sides([_, q]) = &mut c.reach else {
                    return Err(Failure::new("MODEL_ERROR", "This contour flange has no second distance.")
                        .hint("`input.setTwoSidesDirection(distanceOne, distanceTwo)` gives it one."));
                };
                *q = self.quantity(args, 0, Kind::Length)?;
            }
            ("operation", Sheet::Base(_) | Sheet::Contour(_)) => {
                if args.index(0)? != NEW_BODY {
                    return Err(needs_fusion("A flange that is not a body of its own")
                        .hint("Leave `operation` as it is, or set it to NewBodyFeatureOperation."));
                }
            }
            ("angle", Sheet::Edge(f)) => f.angle = self.quantity(args, 0, Kind::Angle)?,
            ("bendPositionType", Sheet::Edge(f)) => f.position = position(args, 0)?,
            ("heightDatumType", Sheet::Edge(f)) => f.datum = picked(args, 0, &DATUMS, "FlangeHeightDatumTypes")?,
            ("isFlipped", Sheet::Edge(f)) => f.flipped = args.flag(0, false),
            ("isMiteredCorners", Sheet::Edge(f)) => f.mitred = args.flag(0, true),
            _ => return Ok(false),
        }
        self.reshape(&Of::Input(handle), |it| *it = sheet)?;
        Ok(true)
    }

    /// The parts of a definition.
    pub(super) fn get_part(&mut self, thing: &Thing, prop: &str) -> Got<Option<Value>> {
        let of = match thing {
            Thing::Definition(id) => return self.get_sheet_given(&Of::Feature(id.clone()), prop),
            Thing::Edges(of) | Thing::Edge(of, _) | Thing::Radius(of) => of.clone(),
            _ => return Ok(None),
        };
        let sheet = self.sheet_of(&of)?;
        if let Thing::Radius(_) = thing {
            let (Sheet::Edge(EdgeFlange { radius, .. }) | Sheet::Contour(Contour { radius, .. })) = &sheet else {
                return Ok(None);
            };
            return Ok(Some(match (prop, radius) {
                ("isOverridden", radius) => radius.is_some().into(),
                ("isTemporary", _) => of.is_input().into(),
                ("bendRadius" | "bendRadiusValue", Some(q)) => self.one_of(&of, q, prop.ends_with("Value")),
                ("bendRadius" | "bendRadiusValue", None) => Value::Null,
                _ => return Ok(None),
            }));
        }
        let Sheet::Edge(f) = sheet else { return Ok(None) };
        Ok(Some(match thing {
            Thing::Edges(_) if prop == "count" => (f.edges.len() as f64).into(),
            Thing::Edge(_, i) => {
                let FlangeEdge { edge, width } = f.edges.get(*i).cloned().ok_or_else(no_edge)?;
                match (prop, &width) {
                    ("isTemporary", _) => of.is_input().into(),
                    ("widthType", _) => edge_definition(&width).1.into(),
                    ("edge", _) => self.edge_there(&of, &edge),
                    ("width" | "widthValue", Width::Symmetric(q))
                    | ("distanceOne" | "distanceOneValue", Width::Sides([q, _]))
                    | ("distanceTwo" | "distanceTwoValue", Width::Sides([_, q]))
                    | ("offsetOne" | "offsetOneValue", Width::Offsets([q, _]))
                    | ("offsetTwo" | "offsetTwoValue", Width::Offsets([_, q])) => {
                        self.one_of(&of, q, prop.ends_with("Value"))
                    }
                    _ => return Ok(None),
                }
            }
            _ => return Ok(None),
        }))
    }

    /// Of the two properties for one length, a feature has the parameter and an input the value.
    fn one_of(&mut self, of: &Of, q: &Quantity, value: bool) -> Value {
        if value == of.is_input() { self.told(of, q) } else { Value::Null }
    }

    /// The edge something was put on. Once that is there, the edge usually is not.
    pub(super) fn edge_there(&mut self, of: &Of, edge: &EdgeRef) -> Value {
        self.edge_obj(edge, &self.sheet_home(of)).map_or(Value::Null, |edge| self.put(edge))
    }

    pub(super) fn sheet_home(&self, of: &Of) -> String {
        match of {
            Of::Input(handle) => match self.at(*handle) {
                Ok(Obj::SheetInput(input)) => input.component.clone(),
                _ => String::new(),
            },
            Of::Feature(id) => self.component_of(id),
        }
    }

    pub(super) fn set_part(&mut self, thing: &Thing, prop: &str, args: &Args) -> Got<bool> {
        let (of, i) = match thing {
            Thing::Edge(of, i) => (of, *i),
            Thing::Radius(of) if prop == "bendRadiusValue" => (of, 0),
            _ => return Ok(false),
        };
        let mut sheet = self.sheet_of(of)?;
        let q = self.quantity(args, 0, Kind::Length)?;
        if let Thing::Radius(_) = thing {
            let Some(radius) = radius(&mut sheet) else { return Ok(false) };
            *radius = Some(q);
        } else {
            let Sheet::Edge(f) = &mut sheet else { return Ok(false) };
            match (prop, f.edges.get_mut(i).map(|e| &mut e.width)) {
                ("widthValue", Some(Width::Symmetric(it)))
                | ("distanceOneValue", Some(Width::Sides([it, _])))
                | ("distanceTwoValue", Some(Width::Sides([_, it])))
                | ("offsetOneValue", Some(Width::Offsets([it, _])))
                | ("offsetTwoValue", Some(Width::Offsets([_, it]))) => *it = q,
                _ => return Ok(false),
            }
        }
        self.reshape(of, |it| *it = sheet)?;
        Ok(true)
    }

    pub(super) fn call_part(&mut self, thing: &Thing, name: &str, args: &Args) -> Got<Option<Value>> {
        let of = match thing {
            Thing::Edges(of) | Thing::Edge(of, _) | Thing::Radius(of) => of.clone(),
            _ => return Ok(None),
        };
        let mut sheet = self.sheet_of(&of)?;
        let home = self.sheet_home(&of);
        if let Thing::Radius(_) = thing {
            let Some(radius) = radius(&mut sheet) else { return Ok(None) };
            *radius = match name {
                "setOverride" => Some(self.quantity(args, 0, Kind::Length)?),
                "clearOverride" => None,
                _ => return Ok(None),
            };
            self.reshape(&of, |it| *it = sheet)?;
            return Ok(Some(true.into()));
        }
        let Sheet::Edge(f) = &mut sheet else { return Ok(None) };
        let mut out = Value::Bool(true);
        match (thing, name) {
            (Thing::Edges(_), "item") => {
                let i = args.index(0)?;
                if i >= f.edges.len() {
                    return Err(Failure::new("FUSION_ERROR", format!("{}: there is no item {i}.", args.what)));
                }
                return Ok(Some(self.put(Obj::Sheet(Thing::Edge(of, i)))));
            }
            (Thing::Edges(_), _) => {
                if !of.is_input() {
                    return Err(added());
                }
                let two = |state: &State| -> Got<[Quantity; 2]> {
                    Ok([state.quantity(args, 1, Kind::Length)?, state.quantity(args, 2, Kind::Length)?])
                };
                let width = match name {
                    "addFullLengthEdge" => Width::Full,
                    "addSymmetricEdge" => Width::Symmetric(self.quantity(args, 1, Kind::Length)?),
                    "addTwoSidedEdge" => Width::Sides(two(self)?),
                    "addTwoOffsetsEdge" => Width::Offsets(two(self)?),
                    _ => return Ok(None),
                };
                let edge = self.one_edge(args, 0, &home)?;
                // An edge that is there already gets the new width.
                let at = f.edges.iter().position(|e| e.edge == edge).unwrap_or(f.edges.len());
                if at < f.edges.len() {
                    f.edges[at].width = width;
                } else {
                    f.edges.push(FlangeEdge { edge, width });
                }
                out = self.put(Obj::Sheet(Thing::Edge(of.clone(), at)));
            }
            (Thing::Edge(_, i), "deleteMe") => {
                if !of.is_input() {
                    return Err(added());
                }
                if *i >= f.edges.len() {
                    return Err(no_edge());
                }
                f.edges.remove(*i);
                // Those after it are one place further to the front now, for whoever holds them too.
                for held in &mut self.objects {
                    if let Obj::Sheet(Thing::Edge(whose, at)) = held
                        && *whose == of
                    {
                        *at = if *at == *i { usize::MAX } else { *at - usize::from(*at > *i && *at != usize::MAX) };
                    }
                }
            }
            _ => return Ok(None),
        }
        self.reshape(&of, |it| *it = sheet)?;
        Ok(Some(out))
    }

    /// Edges to put sheet metal on.
    fn straight_edges(&mut self, args: &Args, i: usize, component: &str) -> Got<Vec<EdgeRef>> {
        let wanted = "straight edges of a sheet metal body";
        let mut out: Vec<EdgeRef> = Vec::new();
        for obj in self.objs(args, i, wanted)? {
            let Obj::Edge(site, e) = obj else { return Err(args.wrong(i, wanted)) };
            let (site, e) = self.current_edge(&site, e)?;
            if self.home(&site.body) != component {
                return Err(args.wrong(i, "edges in the component the feature is in"));
            }
            if !self.is_sheet(&site.body)? {
                return Err(args.wrong(i, "edges of a sheet metal body").hint("Begin the part with a base flange."));
            }
            let edge = self.edge_of(&site, e);
            if !out.contains(&edge) {
                out.push(edge);
            }
        }
        Ok(out)
    }

    /// Whether curves that were given one by one share the points they meet in, as they have to for Fusion.
    fn connected(&self, sketch: &str, ids: &[String]) -> Got<()> {
        let drawing = self.sketch(sketch)?;
        let ends = |id: &str| drawing.curve(id)?.shape.ends();
        let meet = |pair: &[String]| {
            let [one, two] = [ends(&pair[0]), ends(&pair[1])];
            one.zip(two).is_some_and(|(one, two)| one.iter().any(|p| two.contains(p)))
        };
        if ids.windows(2).all(meet) {
            return Ok(());
        }
        Err(Failure::new("MODEL_ERROR", "The curves of an open profile have to share the points where they meet.")
            .hint("Draw each from the last one's end: `sketchLines.addByTwoPoints(line.endSketchPoint, point)`."))
    }

    pub(super) fn one_edge(&mut self, args: &Args, i: usize, component: &str) -> Got<EdgeRef> {
        let [edge] = <[EdgeRef; 1]>::try_from(self.straight_edges(args, i, component)?)
            .map_err(|_| args.wrong(i, "one edge"))?;
        Ok(edge)
    }

    /// The open profile that a contour flange follows.
    fn open_profile(&mut self, args: &Args, i: usize, component: &str) -> Got<(String, Vec<String>)> {
        let wanted = "an array with one open profile of the same component, as component.createOpenProfile makes";
        match &self.objs(args, i, wanted)?[..] {
            [Obj::OpenProfile { sketch: s, curves, .. }] if self.component_of(s) == component => {
                Ok((s.clone(), curves.to_vec()))
            }
            [Obj::OpenProfile { .. }, _, ..] => Err(needs_fusion("A contour flange along several profiles")),
            _ => Err(args.wrong(i, wanted)),
        }
    }

    /// `Component.createOpenProfile`.
    pub(crate) fn new_open_profile(&mut self, component: &str, args: &Args) -> Got<Value> {
        let wanted = "a sketch curve of the same component, or an ObjectCollection of them";
        let mut curves: Vec<(String, String)> = Vec::new();
        for obj in self.objs(args, 0, wanted)? {
            match obj {
                Obj::SketchCurve(s, id) if self.component_of(&s) == component => curves.push((s, id)),
                _ => return Err(args.wrong(0, wanted)),
            }
        }
        let Some((sketch, first)) = curves.first().cloned() else { return Err(args.wrong(0, wanted)) };
        if curves.iter().any(|(s, _)| *s != sketch) {
            return Err(needs_fusion("An open profile from several sketches"));
        }
        let mut against = false;
        let ids = if curves.len() > 1 {
            let ids: Vec<String> = curves.into_iter().map(|(_, id)| id).collect();
            self.connected(&sketch, &ids)?;
            let drawing = self.sketch(&sketch)?;
            let ends = |id: &str| drawing.curve(id)?.shape.ends();
            against = ends(&ids[0]).zip(ends(&ids[1])).is_some_and(|([_, end], next)| !next.contains(&end));
            ids
        } else if args.flag(1, true) {
            self.chained(&sketch, &first)?
        } else {
            vec![first]
        };
        Ok(self.put(Obj::OpenProfile { sketch, curves: ids.into(), against }))
    }

    /// Starts a feature: what the methods that create an input do.
    pub(super) fn begin(&mut self, component: &str, name: &str, args: &Args) -> Got<Option<Value>> {
        let sheet = match name {
            "createBaseFlangeInput" => {
                Sheet::Base(Base { profiles: self.profile_refs(args, 0, component)?, side: Side::One })
            }
            "createEdgeFlangeInput" => {
                let edges = self.straight_edges(args, 0, component)?;
                Sheet::Edge(EdgeFlange {
                    edges: edges.into_iter().map(|edge| FlangeEdge { edge, width: Width::Full }).collect(),
                    distance: self.quantity(args, 1, Kind::Length)?,
                    angle: plain("90.0 deg"),
                    position: BendPosition::Start,
                    datum: HeightDatum::Outer,
                    flipped: false,
                    mitred: true,
                    radius: None,
                })
            }
            "createContourFlangeInput" => {
                let (sketch, curves) = self.open_profile(args, 0, component)?;
                let reach = Reach::One(self.quantity(args, 1, Kind::Length)?);
                Sheet::Contour(Contour { sketch, curves, side: Side::One, reach, radius: None })
            }
            "createHemFeatureInput" => return Ok(Some(self.new_input(component, None))),
            _ => return Ok(None),
        };
        Ok(Some(self.new_input(component, Some(sheet))))
    }

    pub(super) fn new_input(&mut self, component: &str, sheet: Option<Sheet>) -> Value {
        self.put(Obj::SheetInput(Box::new(Input { component: component.to_owned(), sheet })))
    }

    /// What an input of sheet metal can be told besides its properties.
    pub(crate) fn call_shape(&mut self, handle: u32, name: &str, args: &Args) -> Got<Option<Value>> {
        let of = Of::Input(handle);
        if name.ends_with("Hem") {
            return self.set_hem(handle, name, args);
        }
        let mut sheet = self.sheet_of(&of)?;
        match (name, &mut sheet) {
            ("setOneSideDirection", Sheet::Contour(c)) => c.reach = Reach::One(self.quantity(args, 0, Kind::Length)?),
            ("setSymmetricDirection", Sheet::Contour(c)) => {
                c.reach = Reach::Symmetric(self.quantity(args, 0, Kind::Length)?);
            }
            ("setTwoSidesDirection", Sheet::Contour(c)) => {
                c.reach = Reach::Sides([self.quantity(args, 0, Kind::Length)?, self.quantity(args, 1, Kind::Length)?]);
            }
            ("setDistanceExtent", Sheet::Edge(f)) => f.distance = self.quantity(args, 0, Kind::Length)?,
            ("setToObjectExtent", Sheet::Edge(_)) => {
                return Err(needs_fusion("A flange up to an object").hint(
                    "Give its height with `setDistanceExtent`, as an expression that follows the same parameters.",
                ));
            }
            _ => return Ok(None),
        }
        self.reshape(&of, |it| *it = sheet)?;
        Ok(Some(true.into()))
    }

    /// Checks what an input says, and gives it to the document.
    pub(super) fn add_flange(&mut self, component: &str, hem: bool, args: &Args) -> Got<Value> {
        let wanted =
            if hem { "what createHemFeatureInput made" } else { "what one of the create...FlangeInput methods made" };
        let Obj::SheetInput(input) = self.obj(args, 0, wanted)? else { return Err(args.wrong(0, wanted)) };
        let sheet = match input.sheet {
            None if hem => return Err(hems::unsaid()),
            Some(sheet) if matches!(sheet, Sheet::Hem(_)) == hem => sheet,
            _ => return Err(args.wrong(0, wanted)),
        };
        if let Sheet::Base(_) | Sheet::Contour(_) = sheet {
            self.is_active(component)?;
        }
        let id = self.add_sheet(component, sheet)?;
        Ok(self.put(Obj::Feature(id)))
    }

    /// What only a feature of sheet metal has.
    pub(crate) fn get_sheet_feature(&mut self, id: &str, sheet: &Sheet, prop: &str) -> Got<Option<Value>> {
        let of = Of::Feature(id.to_owned());
        Ok(Some(match (prop, sheet) {
            (_, Sheet::Unfold(_) | Sheet::Refold(_)) => return self.get_fold(&of, sheet, prop),
            ("definition", _) => self.put(Obj::Sheet(Thing::Definition(id.to_owned()))),
            ("definitionType", _) => definition(sheet).1.into(),
            ("bendRadiusOverride", Sheet::Hem(_)) => return Err(needs_fusion("A bend radius for one hem")),
            ("bendRadiusOverride", Sheet::Base(_)) => {
                return Err(Failure::new("FUSION_ERROR", "Base flanges do not support sheet metal rule overrides"));
            }
            ("bendRadiusOverride", _) => self.put(Obj::Sheet(Thing::Radius(of))),
            _ => return Ok(None),
        }))
    }
}

/// The radius that a feature has of its own.
fn radius(sheet: &mut Sheet) -> Option<&mut Option<Quantity>> {
    match sheet {
        Sheet::Edge(EdgeFlange { radius, .. }) | Sheet::Contour(Contour { radius, .. }) => Some(radius),
        _ => None,
    }
}

/// Whether a list holds features of sheet metal.
pub(crate) fn is_list(list: &List) -> bool {
    let flanges = matches!(list, List::Features(_, Some("fusion.FlangeFeatures" | "fusion.HemFeatures")));
    matches!(list, List::Rules) || flanges || super::unfold::is_list(list)
}
