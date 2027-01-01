//! Mahito's documents behind the object model of Fusion's API.
//!
//! A script written for Fusion runs here on Mahito's own modeller: `root.sketches.add(...)` means
//! the same thing and makes the same shape. What the modeller cannot do is refused with an error
//! that says so, and never approximated.

mod api;
mod assembly;
mod brep;
mod construction;
mod css;
#[cfg(test)]
mod curve_tests;
mod design;
mod dxf;
mod export;
mod features;
mod geometry;
mod loft;
mod materials;
mod measure;
mod pack;
#[cfg(test)]
mod pattern_tests;
mod render;
mod sheet;
mod sketch;
#[cfg(test)]
mod surface_tests;
mod surfacing;
mod svg;
#[cfg(test)]
mod tests;
mod threads;
mod xml;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use mahito_kernel::{Bounds, Brep, Frame, Nearest, Solid, Surface, V2, V3};
use mahito_model::doc::PathRef;
use mahito_model::sketch::Found;
use mahito_model::{Model, ModelError};
use mahito_script::{Class, Failure, Host, Kind, Method, Object, Prop, Value};
use serde_json::json;

use api::api;
use features::{ExtentIn, Input};
use geometry::Curve3;
use loft::LoftOf;

pub(crate) type Got<T = Value> = Result<T, Failure>;
/// The occurrences that lead to something, from the root. Empty: seen in its own component.
pub(crate) type Path = Arc<[String]>;

/// A body as one of its faces or edges knows it.
#[derive(Clone, Debug)]
pub(crate) struct Site {
    pub path: Path,
    pub body: Arc<str>,
    /// The shape the number of the face or edge counts in.
    pub brep: Arc<Brep>,
    /// The bodies of its component at that time, the body itself among them.
    pub own: Arc<[Arc<mahito_model::Body>]>,
}

impl Site {
    /// Whether the body is in no component, only held. It can be looked at.
    pub fn loose(&self) -> bool {
        self.body.is_empty()
    }

    /// Nothing is made on a loose one, though there can be a face of the design in the same place.
    pub fn in_design(&self) -> Got<()> {
        if self.loose() {
            Err(needs_fusion("Using a face or an edge of a body that is in no component"))
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum ValueIn {
    Real(f64),
    Text(String),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Camera {
    pub eye: V3,
    pub target: V3,
    pub up: V3,
    pub extents: f64,
    pub orientation: usize,
    pub fit: bool,
    pub perspective: bool,
}

/// Which collection, for those that are looked up anew every time they are asked.
#[derive(Clone, Debug)]
pub(crate) enum List {
    Documents,
    Products,
    Components,
    Sketches(String),
    Bodies(Path, String),
    Planes(String),
    Axes(String),
    Places(String),
    Occurrences(String),
    Children(Path),
    AllOccurrences(String),
    /// The features of a component, of one class or all.
    Features(String, Option<&'static str>),
    Joints(String),
    UserParameters,
    AllParameters,
    ModelParameters(String),
    Materials,
    Libraries,
    /// The materials of the library.
    Listed,
    Properties(materials::Material),
    Curves(String, &'static str),
    Points(String),
    Constraints(String),
    Dimensions(String),
    Profiles(String),
    /// The sheet metal rules of the design.
    Rules,
    /// Settled when it was made.
    Fixed(&'static str, Arc<[Obj]>),
}

/// Everything a script can hold.
#[derive(Clone, Debug)]
pub(crate) enum Obj {
    Module(&'static str),
    Class(u32),
    App,
    Document,
    Design,
    Units,
    Viewport,
    Exporter,
    Timeline,
    Camera(Camera),
    Measurer,
    Measured(Nearest),
    /// How far something goes along three axes.
    Turned(Bounds, [V3; 3]),
    /// The bodies and occurrences to look for overlaps between.
    Suspects(Vec<Obj>),
    /// Two of those, and what they have in common, unless that is too thin to tell.
    Overlap(Box<[Obj; 2]>, Option<Arc<Brep>>),
    /// A body that is in no component, only held.
    Loose(Arc<Brep>),

    Point(V3),
    Vector(V3),
    Point2(V2),
    Matrix([f64; 16]),
    Bounds(Bounds),
    /// A box in the parameters of a surface.
    Range(V2, V2),
    Value(ValueIn),
    Group(Vec<Object>),
    Curve(Curve3),
    Surface {
        surface: Surface,
        frame: Frame,
        radius: f64,
    },
    Evaluator(Site, usize),
    Mass {
        /// In kg/cm³.
        density: f64,
        volume: f64,
        area: f64,
        centre: V3,
    },
    Region {
        area: f64,
        /// None if an ellipse or a spline is round it.
        perimeter: Option<f64>,
        centre: V3,
    },
    Material(materials::Material),
    /// Of a material, as one of its properties.
    Density(materials::Material),
    Library,

    List(List),
    Component(String),
    Occurrence(Path),
    Body(Path, Arc<str>),
    Face(Site, usize),
    Loop(Site, usize, usize),
    Edge(Site, usize),
    Vertex(Site, usize),
    OriginPlane(String, &'static str),
    OriginAxis(String, &'static str),
    OriginPoint(Path, String),
    Plane(String),
    Axis(String),
    /// A construction point, as the occurrences that lead to it have it.
    Place(Path, String),
    /// How a construction plane, axis or point is made.
    Definition(String),

    Sketch(String),
    SketchPoint(String, String),
    SketchCurve(String, String),
    Constraint(String, String),
    /// By the name of its parameter.
    Dimension(String, String),
    Profile(String, Arc<Found>),
    /// What a surface or a contour flange follows: curves of a sketch in the order they run in, and whether the one that
    /// was picked first was drawn against that.
    OpenProfile {
        sketch: String,
        curves: Arc<[String]>,
        against: bool,
    },
    ProfileLoop(String, Arc<Found>, usize),
    ProfileCurve(String, Arc<Found>, usize, usize),

    Feature(String),
    Sheet(sheet::Thing),
    Input(Box<Input>),
    /// Of an input for a trim, one of the parts it can take away.
    Cell(u32, usize),
    /// The same of a trim that was made, and whether it took it away.
    MadeCell(Box<(mahito_model::Cell, bool)>),
    SheetInput(Box<sheet::Input>),
    /// The edge sets of a fillet or chamfer that is being put together.
    EdgeSets(u32),
    EdgeSet(String, usize),
    Extent(ExtentIn),
    HolePoints(String),
    /// Curves of a component to sweep along, and whether they close.
    SweepPath(String, Arc<[PathRef]>, bool),
    PathEntity(String, PathRef),
    LoftSections(LoftOf),
    /// By the number it has there.
    LoftSection(LoftOf, u32),
    LoftEnd(LoftOf, u32),
    LoftRails,
    ThreadInfo(threads::Info),
    /// The lists of threads there are.
    ThreadQuery,
    /// The thread of a tapped hole, by the hole.
    HoleThread(String),
    JointSide(assembly::Side),
    Motion(assembly::MotionOf),
    TimelineItem(String),
    UserParameter(String),
    ModelParameter(String),
    Export {
        kind: &'static str,
        filename: String,
        geometry: Value,
        refinement: usize,
        binary: bool,
    },
}

#[derive(Clone)]
pub(crate) struct State {
    pub model: Model,
    objects: Vec<Obj>,
    pub camera: Camera,
    /// What Mahito's own preview asked for besides: every side at once, or some things alone.
    pub every_side: bool,
    pub alone: Option<Vec<Obj>>,
    /// What pictures show the design with, since another state of it.
    change: Option<render::Change>,
    /// What a script that worked should still be told.
    pub notes: Vec<String>,
    pub saved: bool,
    pub modified: bool,
    /// The component that is being worked in.
    active: String,
    /// Counts the model's changes, for what is kept to know when it is out of date.
    revision: u64,
    profiles: HashMap<String, (u64, Vec<Arc<Found>>)>,
    placed: HashMap<Standing, (Arc<Solid>, Arc<Brep>)>,
    /// What pairs of bodies have in common, as of a revision.
    common: (u64, HashMap<measure::Pair, measure::Common>),
}

/// A solid by its address, and where it stands by the bits of its matrix.
type Standing = (usize, [u64; 16]);

/// A body by its id and the occurrences that lead to it, with its solid where they put it.
pub struct Placed {
    pub path: Arc<[String]>,
    pub id: String,
    pub solid: Arc<Solid>,
}

/// A document open for scripts to work on.
pub struct Headless(Mutex<State>);

impl Headless {
    /// `saved` tells whether the document exists as a file.
    pub fn new(model: Model, saved: bool) -> Headless {
        Headless(Mutex::new(State {
            model,
            objects: Vec::new(),
            camera: Camera {
                eye: mahito_kernel::v3(1.0, -1.0, 1.0),
                target: V3::ZERO,
                up: V3::Z,
                extents: 10.0,
                orientation: 7,
                fit: true,
                perspective: false,
            },
            every_side: false,
            alone: None,
            change: None,
            notes: Vec::new(),
            saved,
            modified: false,
            active: mahito_model::doc::ROOT.into(),
            revision: 0,
            profiles: HashMap::new(),
            placed: HashMap::new(),
            common: Default::default(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The model as it is now.
    pub fn model(&self) -> Model {
        self.state().model.clone()
    }

    pub fn modified(&self) -> bool {
        self.state().modified
    }

    /// What the script should be told besides what it returned.
    pub fn notes(&self) -> Vec<String> {
        self.state().notes.clone()
    }

    /// Every body where it stands, in the order `measure` has them.
    pub fn bodies(&self) -> Result<Vec<Placed>, Failure> {
        let mut state = self.state();
        let all = state.solids(mahito_model::doc::ROOT, &brep::no_path())?;
        let placed = |(path, id, _): (Path, String, Arc<Brep>)| {
            let solid = &state.model.body(&id)?.solid;
            let frame = state.frame_at(&path);
            // As the modeller left it: a boolean needs its facets flat, and those of a `Brep` are not.
            let solid = if frame == Frame::WORLD { solid.clone() } else { Arc::new(solid.moved(&frame)) };
            Some(Placed { path, id, solid })
        };
        Ok(all.into_iter().filter_map(placed).collect())
    }

    /// Has pictures show the design faint, with these solids in the colours of what was added and removed.
    pub fn show_change(&self, added: Vec<Arc<Brep>>, removed: Vec<Arc<Brep>>) {
        let parts = |list: Vec<Arc<Brep>>| list.into_iter().map(|brep| export::Part { name: String::new(), brep });
        self.state().change = Some(render::Change { added: parts(added).collect(), removed: parts(removed).collect() });
    }
}

pub(crate) fn failure(error: ModelError) -> Failure {
    let hint = match error.code {
        _ if error.way.is_some() => error.way.map(sheet::way),
        "NEEDS_FUSION" => Some(
            "Fusion may be able to: `ma push` rebuilds the document there, sheet metal with `--sheet-metal`, \
             and `ma fusion run` runs a script in it.",
        ),
        "LOST_REFERENCE" => {
            Some("Something it was built on changed or is gone. Pick it again from the design as it is now.")
        }
        _ => None,
    };
    let failure = Failure::new(error.code, error.to_string());
    match hint {
        Some(hint) => failure.hint(hint),
        None => failure,
    }
}

pub(crate) fn needs_fusion(what: &str) -> Failure {
    failure(ModelError::needs_fusion(what))
}

/// The arguments of a call, with what to say when one is not right.
pub(crate) struct Args<'a> {
    pub what: String,
    names: &'a [String],
    list: Vec<Value>,
}

impl Args<'_> {
    pub fn get(&self, i: usize) -> Option<&Value> {
        self.list.get(i).filter(|v| **v != Value::Null)
    }

    pub fn wrong(&self, i: usize, wanted: &str) -> Failure {
        let name = self.names.get(i).map_or("the argument", String::as_str);
        Failure::new("TYPE_ERROR", format!("{}: {name} must be {wanted}.", self.what))
            .member(self.what.clone())
            .hint(format!("It takes ({}).", self.names.join(", ")))
    }

    pub fn num(&self, i: usize) -> Got<f64> {
        match self.get(i) {
            Some(Value::Num(n)) if n.is_finite() => Ok(*n),
            _ => Err(self.wrong(i, "a number")),
        }
    }

    pub fn index(&self, i: usize) -> Got<usize> {
        let n = self.num(i)?;
        if n >= 0.0 && n.fract() == 0.0 { Ok(n as usize) } else { Err(self.wrong(i, "a whole number")) }
    }

    pub fn text(&self, i: usize) -> Got<&str> {
        match self.get(i) {
            Some(Value::Str(s)) => Ok(s),
            _ => Err(self.wrong(i, "text")),
        }
    }

    pub fn flag(&self, i: usize, default: bool) -> bool {
        match self.get(i) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Num(n)) => *n != 0.0,
            _ => default,
        }
    }
}

impl State {
    /// Hands an object out.
    pub fn put(&mut self, obj: Obj) -> Value {
        Value::Object(self.register(obj))
    }

    pub fn register(&mut self, obj: Obj) -> Object {
        let (kind, name) = match &obj {
            Obj::Module(name) => (Kind::Module, *name),
            Obj::Class(class) => {
                self.objects.push(obj.clone());
                return Object { handle: self.objects.len() as u32 - 1, class: *class };
            }
            other => (Kind::Instance, self.class_name(other)),
        };
        let class = api().find(kind, name).unwrap_or_default();
        self.objects.push(obj);
        Object { handle: self.objects.len() as u32 - 1, class }
    }

    pub fn put_all(&mut self, list: Vec<Obj>) -> Value {
        Value::List(list.into_iter().map(|obj| self.put(obj)).collect())
    }

    /// A collection that will not change.
    pub fn fixed(&mut self, class: &'static str, list: Vec<Obj>) -> Value {
        self.put(Obj::List(List::Fixed(class, list.into())))
    }

    pub fn at(&self, handle: u32) -> Got<&Obj> {
        self.objects.get(handle as usize).ok_or_else(|| Failure::new("TYPE_ERROR", "There is no such object."))
    }

    pub fn replace(&mut self, handle: u32, obj: Obj) {
        if let Some(slot) = self.objects.get_mut(handle as usize) {
            *slot = obj;
        }
    }

    /// The object in an argument.
    pub fn obj(&self, args: &Args, i: usize, wanted: &str) -> Got<Obj> {
        match args.get(i) {
            Some(Value::Object(object)) => Ok(self.at(object.handle)?.clone()),
            _ => Err(args.wrong(i, wanted)),
        }
    }

    /// The objects in an argument that may be one, an array or a collection.
    pub fn objs(&mut self, args: &Args, i: usize, wanted: &str) -> Got<Vec<Obj>> {
        match args.get(i) {
            Some(value) => self.objs_in(&value.clone()).ok_or_else(|| args.wrong(i, wanted)),
            None => Err(args.wrong(i, wanted)),
        }
    }

    pub fn objs_in(&mut self, value: &Value) -> Option<Vec<Obj>> {
        match value {
            Value::List(list) => {
                let parts: Option<Vec<Vec<Obj>>> = list.iter().map(|v| self.objs_in(v)).collect();
                parts.map(|p| p.concat())
            }
            Value::Object(object) => match self.at(object.handle).ok()?.clone() {
                Obj::Group(group) => group.iter().map(|o| self.at(o.handle).ok().cloned()).collect(),
                Obj::List(list) => self.items(&list).ok(),
                other => Some(vec![other]),
            },
            _ => None,
        }
    }

    /// Changes the document from one feature on, and marks what is kept as out of date.
    pub fn change<T>(
        &mut self,
        from: usize,
        change: impl FnOnce(&mut mahito_model::Document) -> Result<T, ModelError>,
    ) -> Got<T> {
        let value = self.model.change(from, change).map_err(failure)?;
        self.touched();
        Ok(value)
    }

    /// Changes one feature, which has to work out afterwards.
    pub fn change_of<T>(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut mahito_model::Document) -> Result<T, ModelError>,
    ) -> Got<T> {
        let value = self.model.edit(id, change).map_err(failure)?;
        self.touched();
        Ok(value)
    }

    /// How a feature is, as `FeatureHealthStates` has it, and why if it is not well.
    pub fn health(&self, id: &str) -> (f64, String) {
        match self.model.issue(id) {
            Some(issue) => (if issue.warning { 1.0 } else { 2.0 }, issue.message.clone()),
            None if self.model.doc.feature(id).is_some_and(|f| f.suppressed) => (3.0, String::new()),
            None => (0.0, String::new()),
        }
    }

    /// Where a sketch, a plane or a joint is. One that is left out is nowhere.
    pub fn frame_of(&self, id: &str) -> Got<Frame> {
        if let Some(frame) = self.model.output(id).and_then(|o| o.frame) {
            return Ok(frame);
        }
        let name = self.model.doc.feature(id).map(|f| self.model.doc.feature_name(f)).unwrap_or_default();
        let why = match self.model.issue(id) {
            Some(issue) => format!("could not be worked out: {}", issue.message),
            None => "is suppressed, or after the marker.".into(),
        };
        Err(Failure::new("MODEL_ERROR", format!("{name} is nowhere, because it {why}")))
    }

    pub fn touched(&mut self) {
        self.revision += 1;
        self.modified = true;
        if self.placed.len() > 4096 {
            self.placed.clear();
        }
    }

    /// The closed regions of a sketch.
    pub fn found(&mut self, sketch: &str) -> Got<Vec<Arc<Found>>> {
        if let Some((revision, found)) = self.profiles.get(sketch)
            && *revision == self.revision
        {
            return Ok(found.clone());
        }
        let found: Vec<Arc<Found>> = self.model.profiles(sketch).map_err(failure)?.into_iter().map(Arc::new).collect();
        self.profiles.insert(sketch.to_owned(), (self.revision, found.clone()));
        Ok(found)
    }

    // --- what an object is -----------------------------------------------------------------

    fn class_name(&self, obj: &Obj) -> &'static str {
        match obj {
            Obj::Module(_) | Obj::Class(_) => "core.Base",
            Obj::App => "core.Application",
            Obj::Document => "fusion.FusionDocument",
            Obj::Design => "fusion.Design",
            Obj::Units => "fusion.FusionUnitsManager",
            Obj::Viewport => "core.Viewport",
            Obj::Exporter => "fusion.ExportManager",
            Obj::Timeline => "fusion.Timeline",
            Obj::Camera(_) => "core.Camera",
            Obj::Measurer => "core.MeasureManager",
            Obj::Measured(_) => "core.MeasureResults",
            Obj::Turned(..) => "core.OrientedBoundingBox3D",
            Obj::Suspects(_) => "fusion.InterferenceInput",
            Obj::Overlap(..) => "fusion.InterferenceResult",
            Obj::Point(_) => "core.Point3D",
            Obj::Vector(_) => "core.Vector3D",
            Obj::Point2(_) => "core.Point2D",
            Obj::Matrix(_) => "core.Matrix3D",
            Obj::Bounds(_) => "core.BoundingBox3D",
            Obj::Range(..) => "core.BoundingBox2D",
            Obj::Value(_) => "core.ValueInput",
            Obj::Group(_) => "core.ObjectCollection",
            Obj::Curve(curve) => curve.class(),
            Obj::Surface { surface, .. } => match surface {
                Surface::Plane { .. } => "core.Plane",
                Surface::Cylinder { .. } => "core.Cylinder",
                Surface::Cone { .. } => "core.Cone",
                Surface::Sphere { .. } => "core.Sphere",
                Surface::Torus { .. } => "core.Torus",
                Surface::Free(_) => "core.NurbsSurface",
            },
            Obj::Evaluator(..) => "core.SurfaceEvaluator",
            Obj::Mass { .. } => "fusion.PhysicalProperties",
            Obj::Region { .. } => "fusion.AreaProperties",
            Obj::Material(_) => "core.Material",
            Obj::Density(_) => "core.FloatProperty",
            Obj::Library => "core.MaterialLibrary",
            Obj::List(list) => match list {
                List::Documents => "core.Documents",
                List::Products => "core.Products",
                List::Components => "fusion.Components",
                List::Sketches(_) => "fusion.Sketches",
                List::Bodies(..) => "fusion.BRepBodies",
                List::Planes(_) => "fusion.ConstructionPlanes",
                List::Axes(_) => "fusion.ConstructionAxes",
                List::Places(_) => "fusion.ConstructionPoints",
                List::Occurrences(_) => "fusion.Occurrences",
                List::Children(_) | List::AllOccurrences(_) => "fusion.OccurrenceList",
                List::Features(_, class) => class.unwrap_or("fusion.Features"),
                List::Joints(_) => "fusion.Joints",
                List::UserParameters => "fusion.UserParameters",
                List::AllParameters => "fusion.ParameterList",
                List::ModelParameters(_) => "fusion.ModelParameters",
                List::Materials | List::Listed => "core.Materials",
                List::Libraries => "core.MaterialLibraries",
                List::Properties(_) => "core.Properties",
                List::Curves(_, class) => class,
                List::Points(_) => "fusion.SketchPoints",
                List::Constraints(_) => "fusion.GeometricConstraints",
                List::Dimensions(_) => "fusion.SketchDimensions",
                List::Profiles(_) => "fusion.Profiles",
                List::Rules => "fusion.SheetMetalRules",
                List::Fixed(class, _) => class,
            },
            Obj::Component(_) => "fusion.Component",
            Obj::Occurrence(_) => "fusion.Occurrence",
            Obj::Body(..) | Obj::Loose(_) => "fusion.BRepBody",
            Obj::Face(..) => "fusion.BRepFace",
            Obj::Loop(..) => "fusion.BRepLoop",
            Obj::Edge(..) => "fusion.BRepEdge",
            Obj::Vertex(..) => "fusion.BRepVertex",
            Obj::OriginPlane(..) | Obj::Plane(_) => "fusion.ConstructionPlane",
            Obj::OriginAxis(..) | Obj::Axis(_) => "fusion.ConstructionAxis",
            Obj::OriginPoint(..) | Obj::Place(..) => "fusion.ConstructionPoint",
            Obj::Definition(id) => self.definition_class(id),
            Obj::Sketch(_) => "fusion.Sketch",
            Obj::SketchPoint(..) => "fusion.SketchPoint",
            Obj::SketchCurve(sketch, curve) => self.curve_class(sketch, curve),
            Obj::Constraint(sketch, id) => self.constraint_class(sketch, id),
            Obj::Dimension(sketch, name) => self.dimension_class(sketch, name),
            Obj::Profile(..) | Obj::OpenProfile { .. } => "fusion.Profile",
            Obj::ProfileLoop(..) => "fusion.ProfileLoop",
            Obj::ProfileCurve(..) => "fusion.ProfileCurve",
            Obj::Feature(id) => self.feature_class(id),
            Obj::Sheet(thing) => self.thing_class(thing),
            Obj::Input(input) => input.class(),
            Obj::Cell(..) | Obj::MadeCell(_) => "fusion.BRepCell",
            Obj::SheetInput(input) => input.class(),
            Obj::EdgeSets(input) => match self.at(*input) {
                Ok(Obj::Input(input)) if input.class == "fusion.ChamferFeatureInput" => "fusion.ChamferEdgeSets",
                _ => "fusion.FilletEdgeSetInputs",
            },
            Obj::EdgeSet(feature, i) => self.edge_set_class(feature, *i),
            Obj::Extent(extent) => extent.class(),
            Obj::HolePoints(_) => "fusion.SketchPointsHolePositionDefinition",
            Obj::SweepPath(..) => "fusion.Path",
            Obj::PathEntity(..) => "fusion.PathEntity",
            Obj::LoftSections(_) => "fusion.LoftSections",
            Obj::LoftSection(..) => "fusion.LoftSection",
            Obj::LoftEnd(of, key) => self.end_class(of, *key),
            Obj::LoftRails => "fusion.LoftCenterLineOrRails",
            Obj::ThreadInfo(_) => "fusion.ThreadInfo",
            Obj::ThreadQuery => "fusion.ThreadDataQuery",
            Obj::HoleThread(_) => "fusion.ThreadFeature",
            Obj::JointSide(_) => "fusion.JointGeometry",
            Obj::Motion(motion) => self.motion_class(motion),
            Obj::TimelineItem(_) => "fusion.TimelineObject",
            Obj::UserParameter(_) => "fusion.UserParameter",
            Obj::ModelParameter(_) => "fusion.ModelParameter",
            Obj::Export { kind, .. } => match *kind {
                "step" => "fusion.STEPExportOptions",
                "stl" => "fusion.STLExportOptions",
                _ => "fusion.C3MFExportOptions",
            },
        }
    }

    /// The items of a collection.
    pub fn items(&mut self, list: &List) -> Got<Vec<Obj>> {
        Ok(match list {
            List::Fixed(_, items) => items.to_vec(),
            List::Documents => vec![Obj::Document],
            List::Products => vec![Obj::Design],
            List::Components => self.model.doc.components.iter().map(|c| Obj::Component(c.id.clone())).collect(),
            List::UserParameters => {
                self.model.doc.parameters.iter().map(|p| Obj::UserParameter(p.name.clone())).collect()
            }
            List::AllParameters => {
                let user = self.model.doc.parameters.iter().map(|p| Obj::UserParameter(p.name.clone()));
                let model = self.model.doc.quantities();
                user.chain(model.iter().map(|(_, _, _, q)| Obj::ModelParameter(q.name.clone()))).collect()
            }
            List::ModelParameters(component) => {
                let all = self.model.doc.quantities();
                let mine = all.iter().filter(|(f, _, _, _)| f.component == *component);
                mine.map(|(_, _, _, q)| Obj::ModelParameter(q.name.clone())).collect()
            }
            List::Materials | List::Libraries | List::Listed | List::Properties(_) => self.material_items(list),
            List::Bodies(path, component) => {
                let mine = self.model.bodies().iter().filter(|b| b.component == *component);
                mine.map(|b| Obj::Body(path.clone(), b.id.as_str().into())).collect()
            }
            List::Occurrences(_) | List::Children(_) | List::AllOccurrences(_) | List::Joints(_) => {
                self.assembly_items(list)
            }
            List::Sketches(component) => self.features_of(component, &["Sketch"]).map(Obj::Sketch).collect(),
            List::Planes(component) => self.features_of(component, &["Plane"]).map(Obj::Plane).collect(),
            List::Axes(component) => self.features_of(component, &["Axis"]).map(Obj::Axis).collect(),
            List::Places(component) => {
                self.features_of(component, &["Point"]).map(|id| Obj::Place(brep::no_path(), id)).collect()
            }
            List::Features(component, Some("fusion.ThreadFeatures")) => self.threads(component),
            List::Features(component, class) => {
                let words = features::words(*class);
                self.features_of(component, words).map(Obj::Feature).collect()
            }
            List::Rules => self.sheet_rules(),
            List::Curves(..) | List::Points(_) | List::Constraints(_) | List::Dimensions(_) | List::Profiles(_) => {
                self.sketch_items(list)?
            }
        })
    }

    fn features_of(&self, component: &str, words: &[&str]) -> impl Iterator<Item = String> + '_ {
        let (component, words): (String, Vec<String>) =
            (component.to_owned(), words.iter().map(|w| (*w).to_owned()).collect());
        self.model
            .doc
            .timeline
            .iter()
            .take(self.model.marker())
            .filter(move |f| f.component == component && words.iter().any(|w| w == f.what.word()))
            .map(|f| f.id.clone())
    }

    /// Whether two objects stand for the same thing.
    fn is_same(&self, a: &Obj, b: &Obj) -> bool {
        use Obj::*;
        match (a, b) {
            (App, App) | (Document, Document) | (Design, Design) | (Units, Units) | (Timeline, Timeline) => true,
            (Component(a), Component(b))
            | (Sketch(a), Sketch(b))
            | (Feature(a), Feature(b))
            | (HoleThread(a), HoleThread(b))
            | (Plane(a), Plane(b))
            | (Axis(a), Axis(b))
            | (TimelineItem(a), TimelineItem(b))
            | (UserParameter(a), UserParameter(b))
            | (ModelParameter(a), ModelParameter(b)) => a == b,
            (Occurrence(a), Occurrence(b)) => a == b,
            (Material(a), Material(b)) => a == b,
            (Sheet(a), Sheet(b)) => a == b,
            (Body(p, a), Body(q, b)) => p == q && a == b,
            (Place(p, a), Place(q, b)) | (OriginPoint(p, a), OriginPoint(q, b)) => p == q && a == b,
            (OriginPlane(p, a), OriginPlane(q, b)) | (OriginAxis(p, a), OriginAxis(q, b)) => p == q && a == b,
            (SketchPoint(p, a), SketchPoint(q, b))
            | (SketchCurve(p, a), SketchCurve(q, b))
            | (Constraint(p, a), Constraint(q, b))
            | (Dimension(p, a), Dimension(q, b)) => p == q && a == b,
            (OpenProfile { sketch: p, curves: a, against: v }, OpenProfile { sketch: q, curves: b, against: w }) => {
                p == q && a == b && v == w
            }
            (LoftSection(p, a), LoftSection(q, b)) => p == q && a == b,
            (Profile(p, a), Profile(q, b)) => p == q && a.curves == b.curves && a.inside.dist(b.inside) < 1e-6,
            (Face(p, a), Face(q, b)) => self.same_part(p, q, *a, *b, |s, site, i| s.current_face(site, i)),
            (Edge(p, a), Edge(q, b)) => self.same_part(p, q, *a, *b, |s, site, i| s.current_edge(site, i)),
            (Vertex(p, a), Vertex(q, b)) => self.same_part(p, q, *a, *b, |s, site, i| s.current_vertex(site, i)),
            _ => false,
        }
    }

    fn same_part(
        &self,
        p: &Site,
        q: &Site,
        a: usize,
        b: usize,
        now: impl Fn(&State, &Site, usize) -> Got<(Site, usize)>,
    ) -> bool {
        if p.path != q.path {
            return false;
        }
        match (now(self, p, a), now(self, q, b)) {
            (Ok((p, a)), Ok((q, b))) => p.body == q.body && a == b,
            _ => false,
        }
    }

    // --- reading, writing, calling ---------------------------------------------------------

    fn get(&mut self, handle: u32, prop: &str) -> Got<Option<Value>> {
        let obj = self.at(handle)?.clone();
        if prop == "objectType" {
            return Ok(Some(format!("adsk::{}", self.class_name(&obj).replace('.', "::")).into()));
        }
        if prop == "isValid" {
            return Ok(Some(self.is_valid(&obj).into()));
        }
        if let Obj::List(list) = &obj {
            let list = match list {
                List::Bodies(..) | List::Fixed(..) if prop == "count" => {
                    let count = match list {
                        List::Fixed(_, items) => items.len(),
                        _ => self.items(list)?.len(),
                    };
                    return Ok(Some((count as f64).into()));
                }
                list => list,
            };
            if prop == "count" {
                return Ok(Some((self.items(list)?.len() as f64).into()));
            }
        }
        match &obj {
            Obj::App
            | Obj::Document
            | Obj::Design
            | Obj::Units
            | Obj::Viewport
            | Obj::Timeline
            | Obj::Camera(_)
            | Obj::TimelineItem(_)
            | Obj::UserParameter(_)
            | Obj::ModelParameter(_)
            | Obj::Export { .. } => self.get_design(handle, &obj, prop),
            Obj::Point(_)
            | Obj::Vector(_)
            | Obj::Point2(_)
            | Obj::Matrix(_)
            | Obj::Bounds(_)
            | Obj::Range(..)
            | Obj::Value(_)
            | Obj::Group(_)
            | Obj::Curve(_)
            | Obj::Surface { .. }
            | Obj::Mass { .. }
            | Obj::Region { .. } => {
                let got = self.get_geometry(&obj, prop);
                match obj {
                    Obj::Region { perimeter: None, .. } if prop == "perimeter" => Err(sketch::free_profile()),
                    _ => Ok(got),
                }
            }
            Obj::Measured(_) | Obj::Turned(..) | Obj::Suspects(_) | Obj::Overlap(..) | Obj::Loose(_) => {
                self.get_measured(&obj, prop)
            }
            Obj::Material(_) | Obj::Density(_) | Obj::Library => self.get_material(&obj, prop),
            Obj::Body(..) | Obj::Face(..) | Obj::Loop(..) | Obj::Edge(..) | Obj::Vertex(..) | Obj::Evaluator(..) => {
                self.get_brep(&obj, prop)
            }
            Obj::Component(_)
            | Obj::Occurrence(_)
            | Obj::JointSide(_)
            | Obj::Motion(_)
            | Obj::List(List::Occurrences(_)) => self.get_assembly(&obj, prop),
            Obj::Feature(id) if self.feature_class(id) == "fusion.Joint" => self.get_assembly(&obj, prop),
            Obj::Sketch(_)
            | Obj::SketchPoint(..)
            | Obj::SketchCurve(..)
            | Obj::Constraint(..)
            | Obj::Dimension(..)
            | Obj::Profile(..)
            | Obj::OpenProfile { .. }
            | Obj::ProfileLoop(..)
            | Obj::ProfileCurve(..)
            | Obj::List(List::Curves(..)) => self.get_sketch(&obj, prop),
            Obj::OriginPlane(..)
            | Obj::OriginAxis(..)
            | Obj::OriginPoint(..)
            | Obj::Plane(_)
            | Obj::Axis(_)
            | Obj::Place(..)
            | Obj::Definition(_) => self.get_construction(&obj, prop),
            Obj::ThreadInfo(_) | Obj::ThreadQuery | Obj::HoleThread(_) => self.get_thread(&obj, prop),
            Obj::Sheet(thing) => self.get_sheet(thing, prop),
            Obj::Cell(..) | Obj::MadeCell(_) => self.get_cell(&obj, prop),
            Obj::SheetInput(_) => self.get_sheet_given(&sheet::Of::Input(handle), prop),
            Obj::List(List::Features(_, Some("fusion.ThreadFeatures"))) if prop == "threadDataQuery" => {
                Ok(Some(self.put(Obj::ThreadQuery)))
            }
            Obj::List(List::Features(_, None))
            | Obj::Feature(_)
            | Obj::Input(_)
            | Obj::EdgeSets(_)
            | Obj::EdgeSet(..)
            | Obj::Extent(_)
            | Obj::HolePoints(_)
            | Obj::SweepPath(..)
            | Obj::PathEntity(..) => self.get_feature(handle, &obj, prop),
            Obj::LoftSections(_) | Obj::LoftSection(..) | Obj::LoftEnd(..) | Obj::LoftRails => {
                self.get_loft(&obj, prop)
            }
            Obj::Module(_) | Obj::Class(_) | Obj::Exporter | Obj::Measurer | Obj::List(_) => Ok(None),
        }
    }

    fn set(&mut self, handle: u32, prop: &str, args: &Args) -> Got<bool> {
        let obj = self.at(handle)?.clone();
        match &obj {
            Obj::Point(_) | Obj::Vector(_) | Obj::Point2(_) | Obj::Matrix(_) | Obj::Bounds(_) => {
                self.set_geometry(handle, obj, prop, args)
            }
            Obj::Camera(_)
            | Obj::Viewport
            | Obj::Units
            | Obj::Timeline
            | Obj::TimelineItem(_)
            | Obj::UserParameter(_)
            | Obj::ModelParameter(_)
            | Obj::Export { .. } => self.set_design(handle, &obj, prop, args),
            Obj::Body(..) | Obj::Component(_) | Obj::Occurrence(_) | Obj::Motion(_) => {
                self.set_assembly(&obj, prop, args)
            }
            Obj::Feature(id) if self.feature_class(id) == "fusion.Joint" => self.set_assembly(&obj, prop, args),
            Obj::Sketch(_) | Obj::SketchPoint(..) | Obj::SketchCurve(..) | Obj::Dimension(..) => {
                self.set_sketch(&obj, prop, args)
            }
            Obj::Material(_) | Obj::Density(_) => self.set_material(&obj, prop, args),
            Obj::Loose(_) => Err(needs_fusion("Changing a body that is in no component")),
            Obj::Suspects(_) if prop == "areCoincidentFacesIncluded" => {
                if args.flag(0, false) {
                    Err(needs_fusion("Listing bodies that only touch"))
                } else {
                    Ok(true)
                }
            }
            Obj::Sheet(thing) => self.set_sheet(thing, prop, args),
            Obj::Cell(input, i) => self.set_cell(*input, *i, prop, args),
            Obj::SheetInput(input) => self.set_shape(handle, input, prop, args),
            Obj::Feature(_)
            | Obj::Input(_)
            | Obj::Plane(_)
            | Obj::Axis(_)
            | Obj::Place(..)
            | Obj::OriginPlane(..)
            | Obj::OriginAxis(..)
            | Obj::OriginPoint(..) => self.set_feature(handle, &obj, prop, args),
            Obj::LoftSection(..) => self.set_loft(&obj, prop, args),
            Obj::ThreadInfo(_) | Obj::HoleThread(_) => self.set_thread(handle, &obj, prop, args),
            _ => Ok(false),
        }
    }

    fn call(&mut self, handle: u32, class: &Class, name: &str, args: &Args) -> Got<Option<Value>> {
        let obj = self.at(handle)?.clone();
        if class.kind == Kind::Class {
            return self.call_static(class, name, args);
        }
        if let Obj::List(list) = &obj {
            match name {
                "item" => {
                    let i = args.index(0)?;
                    let item = match list {
                        List::Fixed(_, items) => items.get(i).cloned(),
                        list => self.items(list)?.get(i).cloned(),
                    };
                    let past = || Failure::new("FUSION_ERROR", format!("{}: there is no item {i}.", args.what));
                    return Ok(Some(self.put(item.ok_or_else(past)?)));
                }
                "itemByName" | "itemById" => {
                    let wanted = args.text(0)?.to_owned();
                    let items = self.items(list)?;
                    let hit = items.into_iter().find(|item| match (name, item) {
                        ("itemById", Obj::Component(id)) => *id == wanted,
                        ("itemById", Obj::Density(_)) => wanted == materials::DENSITY,
                        _ => self.name_of(item).is_some_and(|n| n == wanted),
                    });
                    return Ok(Some(hit.map_or(Value::Null, |item| self.put(item))));
                }
                _ => {}
            }
        }
        match &obj {
            Obj::Sheet(_) => self.call_sheet(&obj, name, args),
            Obj::SheetInput(_) => self.call_shape(handle, name, args),
            Obj::List(list) if sheet::is_list(list) => self.call_sheet(&obj, name, args),
            Obj::Measurer | Obj::Loose(_) => self.call_measure(&obj, name, args),
            Obj::Material(_) | Obj::List(List::Materials | List::Listed) => self.call_material(&obj, name, args),
            Obj::Design if name.ends_with("nterference") || name.ends_with("InterferenceInput") => {
                self.call_measure(&obj, name, args)
            }
            Obj::App
            | Obj::Units
            | Obj::Viewport
            | Obj::Exporter
            | Obj::Timeline
            | Obj::TimelineItem(_)
            | Obj::Design
            | Obj::UserParameter(_)
            | Obj::List(List::Products | List::UserParameters) => self.call_design(&obj, name, args),
            Obj::Point(_)
            | Obj::Vector(_)
            | Obj::Point2(_)
            | Obj::Matrix(_)
            | Obj::Bounds(_)
            | Obj::Curve(_)
            | Obj::Group(_)
            | Obj::Surface { .. } => self.call_geometry(handle, obj, name, args),
            Obj::Component(_)
            | Obj::Body(..)
            | Obj::Face(..)
            | Obj::Edge(..)
            | Obj::Vertex(..)
            | Obj::Evaluator(..) => self.call_brep(&obj, name, args),
            Obj::Occurrence(_) | Obj::List(List::Occurrences(_) | List::Joints(_)) => {
                self.call_assembly(&obj, name, args)
            }
            Obj::Feature(id) if self.feature_class(id) == "fusion.Joint" => self.call_assembly(&obj, name, args),
            Obj::Input(input) if input.class == "fusion.JointInput" => self.call_joint_input(handle, name, args),
            Obj::Sketch(_)
            | Obj::SketchPoint(..)
            | Obj::SketchCurve(..)
            | Obj::Constraint(..)
            | Obj::Dimension(..)
            | Obj::Profile(..)
            | Obj::OpenProfile { .. }
            | Obj::List(
                List::Sketches(_) | List::Curves(..) | List::Points(_) | List::Constraints(_) | List::Dimensions(_),
            ) => self.call_sketch(&obj, name, args),
            Obj::ThreadInfo(_) | Obj::ThreadQuery | Obj::HoleThread(_) => self.call_thread(handle, &obj, name, args),
            Obj::LoftSections(_) | Obj::LoftSection(..) | Obj::LoftRails => self.call_loft(&obj, name, args),
            Obj::Plane(_)
            | Obj::Axis(_)
            | Obj::Place(..)
            | Obj::OriginPlane(..)
            | Obj::OriginAxis(..)
            | Obj::OriginPoint(..)
            | Obj::Feature(_)
            | Obj::Input(_)
            | Obj::EdgeSets(_)
            | Obj::SweepPath(..)
            | Obj::List(List::Features(..) | List::Planes(_) | List::Axes(_) | List::Places(_)) => {
                self.call_feature(handle, &obj, name, args)
            }
            _ => Ok(None),
        }
    }

    pub fn name_of(&self, obj: &Obj) -> Option<String> {
        let doc = &self.model.doc;
        match obj {
            Obj::Component(id) if id == mahito_model::doc::ROOT => Some(doc.name.clone()),
            Obj::Component(id) => doc.component(id).map(|c| c.name.clone()),
            Obj::Occurrence(path) => doc.feature(path.last()?).map(|f| doc.feature_name(f)),
            Obj::Body(_, id) => doc.bodies.get(&**id).cloned(),
            Obj::Sketch(id)
            | Obj::Feature(id)
            | Obj::Plane(id)
            | Obj::Axis(id)
            | Obj::Place(_, id)
            | Obj::TimelineItem(id) => doc.feature(id).map(|f| doc.feature_name(f)),
            Obj::HoleThread(id) => self.hole_thread_name(id),
            Obj::Material(_) | Obj::Density(_) | Obj::Library => self.material_name(obj),
            Obj::Sheet(thing) => self.sheet_name(thing),
            Obj::UserParameter(name) | Obj::ModelParameter(name) => Some(name.clone()),
            Obj::Document => Some(doc.name.clone()),
            Obj::OriginPlane(_, name) | Obj::OriginAxis(_, name) => Some((*name).to_owned()),
            _ => None,
        }
    }

    fn is_valid(&self, obj: &Obj) -> bool {
        let doc = &self.model.doc;
        match obj {
            Obj::Component(id) => doc.component(id).is_some(),
            Obj::Occurrence(path) => path.iter().all(|id| doc.feature(id).is_some()),
            Obj::Body(_, id) => self.model.body(id).is_some(),
            Obj::Face(site, i) => self.current_face(site, *i).is_ok(),
            Obj::Edge(site, i) => self.current_edge(site, *i).is_ok(),
            Obj::Vertex(site, v) => self.current_vertex(site, *v).is_ok(),
            Obj::Sketch(id)
            | Obj::Feature(id)
            | Obj::Plane(id)
            | Obj::Axis(id)
            | Obj::Place(_, id)
            | Obj::TimelineItem(id) => doc.feature(id).is_some(),
            Obj::HoleThread(id) => self.hole_thread_name(id).is_some(),
            Obj::LoftSection(of, key) | Obj::LoftEnd(of, key) => self.has_section(of, *key),
            Obj::Material(material) | Obj::Density(material) => self.has_material(material),
            Obj::SketchCurve(s, id) => doc.sketch(s).is_some_and(|s| s.curve(id).is_some()),
            Obj::SketchPoint(s, id) => doc.sketch(s).is_some_and(|s| s.point(id).is_some()),
            Obj::UserParameter(name) => doc.parameters.iter().any(|p| p.name == *name),
            Obj::ModelParameter(name) => doc.quantities().iter().any(|(_, _, _, q)| q.name == *name),
            _ => true,
        }
    }

    fn call_static(&mut self, class: &Class, name: &str, args: &Args) -> Got<Option<Value>> {
        match name {
            "cast" => {
                let Some(Value::Object(object)) = args.get(0) else { return Ok(Some(Value::Null)) };
                let fits = api().class(object.class).is_some_and(|c| c.lineage.contains(&class.name));
                Ok(Some(if fits { Value::Object(*object) } else { Value::Null }))
            }
            "classType" => Ok(Some(class.qualified().replace('.', "::").into())),
            _ => match class.name.as_str() {
                "Application" => Ok(Some(if name == "get" { self.put(Obj::App) } else { Value::Bool(true) })),
                "JointGeometry" => self.joint_geometry(name, args),
                "ThreadInfo" | "ThreadDataQuery" => self.thread_static(class, name, args),
                "DistanceExtentDefinition" | "ThroughAllExtentDefinition" => self.new_extent(class, args),
                _ => self.new_geometry(class, name, args),
            },
        }
    }
}

impl Host for Headless {
    fn name(&self) -> &'static str {
        "Mahito"
    }

    fn namespaces(&self) -> Vec<(String, Object)> {
        let mut state = self.state();
        ["core", "fusion"].map(|name| (name.to_owned(), state.register(Obj::Module(name)))).into()
    }

    fn roots(&self) -> Got<Vec<(String, Value)>> {
        let mut state = self.state();
        let root = Obj::Component(mahito_model::doc::ROOT.into());
        Ok([("app", Obj::App), ("doc", Obj::Document), ("design", Obj::Design), ("root", root)]
            .into_iter()
            .map(|(name, obj)| (name.to_owned(), state.put(obj)))
            .chain([("ui".to_owned(), Value::Null), ("cam".to_owned(), Value::Null)])
            .collect())
    }

    fn class(&self, class: u32) -> Option<Arc<Class>> {
        api().class(class).cloned()
    }

    fn class_of(&self, handle: u32) -> Option<u32> {
        let state = self.state();
        match state.at(handle).ok()? {
            Obj::Module(name) => api().find(Kind::Module, name),
            Obj::Class(class) => Some(*class),
            other => api().find(Kind::Instance, state.class_name(other)),
        }
    }

    fn objects(&self) -> usize {
        self.state().objects.len()
    }

    fn get(&self, handle: u32, class: &Class, prop: &Prop) -> Got {
        let got = self.state().get(handle, &prop.name)?;
        got.ok_or_else(|| Failure::new("INTERNAL", format!("{}.{} has no code.", class.qualified(), prop.name)))
    }

    fn set(&self, handle: u32, class: &Class, prop: &Prop, value: Value) -> Got<()> {
        let what = format!("{}.{}", class.qualified(), prop.name);
        let names = [prop.name.clone()];
        let args = Args { what: what.clone(), names: &names, list: vec![value] };
        if self.state().set(handle, &prop.name, &args)? {
            Ok(())
        } else {
            Err(Failure::new("INTERNAL", format!("{what} has no code to set it.")))
        }
    }

    fn call(
        &self,
        handle: u32,
        class: &Class,
        method: &Method,
        mut args: Vec<Value>,
        named: Vec<(String, Value)>,
    ) -> Got {
        let what = format!("{}.{}", class.qualified(), method.name);
        for (name, value) in named {
            let Some(i) = method.params.iter().position(|p| *p == name) else {
                let takes = format!("It takes ({}).", method.params.join(", "));
                return Err(Failure::new("TYPE_ERROR", format!("{what} has no parameter '{name}'.")).hint(takes));
            };
            if args.len() <= i {
                args.resize(i + 1, Value::Null);
            }
            args[i] = value;
        }
        let args = Args { what: what.clone(), names: &method.params, list: args };
        let got = self.state().call(handle, class, &method.name, &args)?;
        got.ok_or_else(|| Failure::new("INTERNAL", format!("{what} has no code.")))
    }

    fn member(&self, handle: u32, name: &str) -> Got<Option<Object>> {
        let mut state = self.state();
        let Obj::Module(module) = *state.at(handle)? else { return Ok(None) };
        let class = api().find(Kind::Class, &format!("{module}.{name}"));
        Ok(class.map(|class| state.register(Obj::Class(class))))
    }

    fn same(&self, a: u32, b: u32) -> bool {
        let state = self.state();
        a == b || matches!((state.at(a), state.at(b)), (Ok(a), Ok(b)) if state.is_same(a, b))
    }

    fn describe(&self, target: &str, limit: usize) -> Got {
        let short = target.trim_start_matches("adsk.");
        let short = short
            .split_once('.')
            .map_or(short, |(module, rest)| if ["core", "fusion"].contains(&module) { rest } else { short });
        let (class, member) = short.split_once('.').map_or((short, None), |(c, m)| (c, Some(m)));
        // A class comes twice: as its objects, and as itself with what is static. An enumeration once.
        let found: Vec<&Arc<Class>> = api().classes().filter(|c| c.name.eq_ignore_ascii_case(class)).collect();
        if let Some(first) = found.first() {
            let Some(member) = member else {
                let mut all = Class::clone(first);
                all.methods.extend(found[1..].iter().flat_map(|c| c.methods.iter().cloned()));
                return Ok(Value::from(&all.members()));
            };
            let is = |name: &str| name.eq_ignore_ascii_case(member);
            for class in &found {
                let method = class.methods.iter().find(|m| is(&m.name));
                let prop = class.props.iter().find(|p| is(&p.name));
                let constant = class.consts.iter().find(|(name, _)| is(name));
                let name = method.map(|m| &m.name).or(prop.map(|p| &p.name)).or(constant.map(|(name, _)| name));
                if let Some(name) = name {
                    return Ok(Value::from(&json!({
                        "member": format!("{}.{name}", class.qualified()),
                        "signature": method.map(|m| format!("{name}({})", m.params.join(", "))),
                        "readonly": prop.map(|p| p.readonly),
                    })));
                }
            }
        }
        let wanted = short.to_ascii_lowercase();
        let mut hits: Vec<String> = Vec::new();
        for class in api().classes() {
            let members = class.props.iter().map(|p| &p.name).chain(class.methods.iter().map(|m| &m.name));
            let members = members.chain(class.consts.iter().map(|(name, _)| name));
            let names = members.map(|name| format!("{}.{name}", class.qualified()));
            for name in std::iter::once(class.qualified()).chain(names) {
                let last = name.rsplit('.').next().unwrap_or_default();
                if last.to_ascii_lowercase().contains(&wanted) && !hits.contains(&name) {
                    hits.push(name);
                }
            }
        }
        if hits.is_empty() {
            let message = format!("Nothing in Mahito's own part of the API is named like '{target}'.");
            return Err(Failure::new("NO_MEMBER", message).hint("`ma fusion describe` looks it up in Fusion's."));
        }
        Ok(Value::from(&json!({ "count": hits.len(), "matches": hits.into_iter().take(limit).collect::<Vec<_>>() })))
    }

    fn missing(&self, _: &Class) -> String {
        "This is Mahito's own modeller, which has part of Fusion's API; if Fusion has this, `ma fusion run` can use it."
            .into()
    }

    fn service(&self, name: &str, args: &[Value]) -> Got {
        self.state().service(name, args)
    }
}
