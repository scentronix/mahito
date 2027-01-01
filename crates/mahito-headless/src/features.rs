//! Features: the inputs they are made from, and what can be read back from them.

use std::collections::BTreeMap;

use mahito_kernel::{EdgeCurve, V3, tangent_chain};
use mahito_model::doc::{
    Area, AxisRef, Chamfer, Circular, Combine, Direction, EdgeRef, EdgeSet, End, Extent, Extrude, FaceRef, Far, Fillet,
    Head, Hole, Line, Loft, Mirror, Motion, Operation, PathPattern, PathRef, Place, PlaneRef, ProfileRef, Quantity,
    Reach, Rectangular, Repeated, Revolve, Row, Shell, Side, Start, Sweep, Target, Thin, Threaded, Until, Wall, Way,
    What,
};
use mahito_model::eval::{find_edge, find_face, find_vertex};
use mahito_model::sketch::Shape;
use mahito_model::units::Kind;
use mahito_script::{Failure, Value};

use crate::brep::no_path;
use crate::loft::{Given, LoftOf};
use crate::threads::Info;
use crate::{Args, Got, List, Obj, State, ValueIn, failure, needs_fusion};

/// The collection of each kind of feature, with the class of its members, of what they are made
/// from, and the word the document has for them.
const KINDS: [(&str, &str, &str, &str); 18] = [
    ("fusion.ExtrudeFeatures", "fusion.ExtrudeFeature", "fusion.ExtrudeFeatureInput", "Extrude"),
    ("fusion.RevolveFeatures", "fusion.RevolveFeature", "fusion.RevolveFeatureInput", "Revolve"),
    ("fusion.SweepFeatures", "fusion.SweepFeature", "fusion.SweepFeatureInput", "Sweep"),
    ("fusion.LoftFeatures", "fusion.LoftFeature", "fusion.LoftFeatureInput", "Loft"),
    ("fusion.HoleFeatures", "fusion.HoleFeature", "fusion.HoleFeatureInput", "Hole"),
    ("fusion.ThreadFeatures", "fusion.ThreadFeature", "fusion.ThreadFeatureInput", "Thread"),
    ("fusion.FilletFeatures", "fusion.FilletFeature", "fusion.FilletFeatureInput", "Fillet"),
    ("fusion.ChamferFeatures", "fusion.ChamferFeature", "fusion.ChamferFeatureInput", "Chamfer"),
    ("fusion.ShellFeatures", "fusion.ShellFeature", "fusion.ShellFeatureInput", "Shell"),
    ("fusion.CombineFeatures", "fusion.CombineFeature", "fusion.CombineFeatureInput", "Combine"),
    ("fusion.MirrorFeatures", "fusion.MirrorFeature", "fusion.MirrorFeatureInput", "Mirror"),
    (
        "fusion.RectangularPatternFeatures",
        "fusion.RectangularPatternFeature",
        "fusion.RectangularPatternFeatureInput",
        "R-Pattern",
    ),
    (
        "fusion.CircularPatternFeatures",
        "fusion.CircularPatternFeature",
        "fusion.CircularPatternFeatureInput",
        "C-Pattern",
    ),
    ("fusion.PathPatternFeatures", "fusion.PathPatternFeature", "fusion.PathPatternFeatureInput", "PathPattern"),
    ("fusion.FlangeFeatures", "fusion.FlangeFeature", "", "Flange"),
    ("fusion.HemFeatures", "fusion.HemFeature", "", "Hem"),
    ("fusion.UnfoldFeatures", "fusion.UnfoldFeature", "", "Unfold"),
    ("fusion.RefoldFeatures", "fusion.RefoldFeature", "", "Refold"),
];

const ALL_WORDS: [&str; 18] = [
    "Extrude",
    "Revolve",
    "Sweep",
    "Loft",
    "Hole",
    "Thread",
    "Fillet",
    "Chamfer",
    "Shell",
    "Combine",
    "Mirror",
    "R-Pattern",
    "C-Pattern",
    "PathPattern",
    "Flange",
    "Hem",
    "Unfold",
    "Refold",
];

/// The words of the features a collection holds.
pub(crate) fn words(class: Option<&'static str>) -> &'static [&'static str] {
    match class.and_then(|class| KINDS.iter().position(|k| k.0 == class)) {
        Some(i) => &ALL_WORDS[i..=i],
        None => &ALL_WORDS,
    }
}

/// What a feature is made from: profiles, flat faces, or one open profile.
struct Drawn {
    profiles: Vec<ProfileRef>,
    faces: Vec<Area>,
    open: Option<Line>,
}

/// A feature being put together. Nothing happens until it is added.
#[derive(Clone, Debug)]
pub(crate) struct Input {
    pub class: &'static str,
    pub component: String,
    /// The properties that were set, as they were given.
    pub given: BTreeMap<String, Value>,
    extent: Option<Extent>,
    thin: Option<Thin>,
    depth: Option<Quantity>,
    head: Option<Head>,
    points: Option<(String, Vec<String>)>,
    second: Option<(Value, Value, Value)>,
    sets: Vec<EdgeSet>,
    /// What a construction plane, axis or point is to be.
    pub made: Option<What>,
    pub sections: Vec<Given>,
    pub motion: Motion,
}

impl Input {
    pub fn new(class: &'static str, component: &str) -> Input {
        Input {
            class,
            component: component.to_owned(),
            given: BTreeMap::new(),
            extent: None,
            thin: None,
            depth: None,
            head: None,
            points: None,
            second: None,
            sets: Vec::new(),
            made: None,
            sections: Vec::new(),
            motion: Motion::Rigid,
        }
    }

    pub fn class(&self) -> &'static str {
        self.class
    }

    /// Reads a property that was set earlier the way an argument is read.
    pub fn read<T>(&self, prop: &str, read: impl FnOnce(&Args) -> Got<T>) -> Got<T> {
        let names = [prop.to_owned()];
        let list = self.given.get(prop).cloned().into_iter().collect();
        read(&Args { what: format!("{}.{prop}", self.class), names: &names, list })
    }

    pub fn missing(&self, what: &str) -> Failure {
        Failure::new("MODEL_ERROR", format!("The {} has no {what} yet.", self.class.trim_start_matches("fusion.")))
    }
}

/// How far something goes, as the API describes it.
#[derive(Clone, Debug)]
pub(crate) enum ExtentIn {
    Distance(Value),
    All {
        back: bool,
    },
    Symmetric {
        distance: Value,
        taper: Value,
        full: bool,
    },
    Angle {
        angle: Value,
        symmetric: bool,
    },
    Angles {
        one: Value,
        two: Value,
    },
    /// How far a revolution turns, up to something.
    Until(Value),
    /// These say where something starts, and not how far it goes.
    AtProfile,
    From(Value),
    /// At something, or up to it.
    At {
        entity: Value,
        offset: Value,
    },
    To {
        entity: Value,
        offset: Value,
        chained: bool,
        last: bool,
        hint: Option<V3>,
        /// For one that was read from an extrusion: the way that goes, which Fusion then says for the hint.
        went: Option<V3>,
    },
}

impl ExtentIn {
    pub fn class(&self) -> &'static str {
        match self {
            ExtentIn::Distance(_) => "fusion.DistanceExtentDefinition",
            ExtentIn::All { .. } => "fusion.ThroughAllExtentDefinition",
            ExtentIn::Symmetric { .. } => "fusion.SymmetricExtentDefinition",
            ExtentIn::Angle { .. } => "fusion.AngleExtentDefinition",
            ExtentIn::Angles { .. } => "fusion.TwoSidesAngleExtentDefinition",
            ExtentIn::Until(_) => "fusion.OneSideToExtentDefinition",
            ExtentIn::AtProfile => "fusion.ProfilePlaneStartDefinition",
            ExtentIn::From(_) => "fusion.OffsetStartDefinition",
            ExtentIn::At { .. } => "fusion.FromEntityStartDefinition",
            ExtentIn::To { .. } => "fusion.ToEntityExtentDefinition",
        }
    }
}

const ZERO: &str = "0 deg";

fn thin_only() -> Failure {
    Failure::new("MODEL_ERROR", "An open profile bounds nothing, so only a thin extrusion can be made of it.")
        .hint("Call `setThinExtrude` on the input.")
}

pub(crate) fn plain(expression: &str) -> Quantity {
    Quantity { name: String::new(), expression: expression.to_owned() }
}

/// The same amount the other way.
/// No extent takes "symmetric" for a direction, whatever its documentation says.
fn both_ways(args: &Args, i: usize) -> Failure {
    let all = "adsk.fusion.ThroughAllExtentDefinition.create()";
    args.wrong(i, "PositiveExtentDirection or NegativeExtentDirection").hint(format!(
        "For both ways, use `setSymmetricExtent`, or `setTwoSidesExtent({all}, {all})` to go through everything."
    ))
}

fn negated(q: Quantity) -> Quantity {
    let text = q.expression.trim();
    let bare = text.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '.')
        && !text.contains(['+', '-', '*', '/', '(', '^']);
    plain(&match text.strip_prefix('-') {
        Some(rest) if !rest.contains(['+', '-', '*', '/', '(', '^']) => rest.trim_start().to_owned(),
        _ if bare => format!("-{text}"),
        _ => format!("-({text})"),
    })
}

impl State {
    pub(crate) fn feature_class(&self, id: &str) -> &'static str {
        let Some(feature) = self.model.doc.feature(id) else { return "fusion.Feature" };
        if matches!(feature.what, What::Joint(_)) {
            return "fusion.Joint";
        }
        let word = feature.what.word();
        KINDS.iter().find(|k| k.3 == word).map_or("fusion.Feature", |k| k.1)
    }

    fn edge_sets(&self, id: &str) -> &[EdgeSet] {
        match self.model.doc.feature(id).map(|f| &f.what) {
            Some(What::Fillet(Fillet { sets }) | What::Chamfer(Chamfer { sets })) => sets,
            _ => &[],
        }
    }

    pub(crate) fn edge_set_class(&self, id: &str, i: usize) -> &'static str {
        match self.model.doc.feature(id).map(|f| &f.what) {
            Some(What::Chamfer(c)) if c.sets.get(i).is_some_and(|s| s.second.is_some()) => {
                "fusion.TwoDistancesChamferEdgeSet"
            }
            Some(What::Chamfer(_)) => "fusion.EqualDistanceChamferEdgeSet",
            _ => "fusion.ConstantRadiusFilletEdgeSet",
        }
    }

    pub fn add_feature(&mut self, component: &str, what: What) -> Got<String> {
        let id = self.model.add(component, what).map_err(failure)?;
        self.touched();
        Ok(id)
    }

    pub fn delete_feature(&mut self, id: &str) -> Got<Option<Value>> {
        self.model.remove(id).map_err(failure)?;
        self.touched();
        Ok(Some(true.into()))
    }

    pub fn rename_feature(&mut self, id: &str, args: &Args) -> Got<bool> {
        let name = args.text(0)?;
        if name.is_empty() {
            return Err(args.wrong(0, "a name"));
        }
        let end = self.model.doc.timeline.len();
        self.change(end, |doc| {
            let Some(feature) = doc.feature(id).filter(|f| f.name != name) else { return Ok(()) };
            let name = doc.free_name(name, id, &feature.component, &feature.what);
            if let Some(f) = doc.feature_mut(id) {
                f.name = name;
            }
            Ok(())
        })?;
        Ok(true)
    }

    // --- reading arguments -----------------------------------------------------------------

    /// A dimension, from a `ValueInput`.
    pub fn quantity(&self, args: &Args, i: usize, kind: Kind) -> Got<Quantity> {
        let wanted = "a ValueInput, as adsk.core.ValueInput.createByString('10 mm') makes";
        match self.obj(args, i, wanted)? {
            Obj::Value(ValueIn::Real(v)) => Ok(plain(&self.model.doc.units.show(v, kind))),
            Obj::Value(ValueIn::Text(text)) => {
                // Checked here, where it is still known which argument it was.
                self.model.evaluate(&text, kind).map_err(failure)?;
                Ok(plain(&text))
            }
            _ => Err(args.wrong(i, wanted)),
        }
    }

    fn taper(&self, args: &Args, i: usize) -> Got<Quantity> {
        if args.get(i).is_none() { Ok(plain(ZERO)) } else { self.turn(args, i) }
    }

    pub fn profile_refs(&mut self, args: &Args, i: usize, component: &str) -> Got<Vec<ProfileRef>> {
        let Drawn { profiles, faces, open } = self.areas(args, i, component)?;
        if open.is_some() {
            return Err(needs_fusion("A sweep or a flange of curves that do not close"));
        }
        if faces.is_empty() { Ok(profiles) } else { Err(needs_fusion("A sweep or a flange of a face")) }
    }

    fn areas(&mut self, args: &Args, i: usize, component: &str) -> Got<Drawn> {
        let wanted = "a Profile, a flat face, or an ObjectCollection of them";
        let (mut out, mut faces) = (Vec::new(), Vec::new());
        let all = self.objs(args, i, wanted)?;
        for obj in &all {
            if let Obj::OpenProfile(s, curves) = obj
                && self.component_of(s) == component
            {
                if all.len() > 1 {
                    return Err(needs_fusion("One extrusion of an open profile and others"));
                }
                let open = Some(Line { sketch: s.clone(), curves: curves.to_vec() });
                return Ok(Drawn { profiles: out, faces, open });
            }
        }
        for obj in all {
            match obj {
                Obj::Profile(s, _) if self.component_of(&s) != component => {
                    return Err(args.wrong(i, "a profile of a sketch in the same component"));
                }
                Obj::Profile(s, found) => out.push(found.refer(&s)),
                Obj::Face(site, _) if self.home(&site.body) != component => {
                    return Err(args.wrong(i, "a face of a body in the same component"));
                }
                Obj::Face(site, f) => {
                    let (site, f) = self.current_face(&site, f)?;
                    if !site.brep.surface(f).is_plane() {
                        return Err(args.wrong(i, "a face that is flat"));
                    }
                    faces.push(Area { face: self.face_of(&site, f), round: Vec::new() });
                }
                _ => return Err(args.wrong(i, wanted)),
            }
        }
        if out.is_empty() && faces.is_empty() {
            return Err(args.wrong(i, wanted));
        }
        Ok(Drawn { profiles: out, faces, open: None })
    }

    fn body_ids(&mut self, args: &Args, i: usize, component: &str) -> Got<Vec<String>> {
        let mut out = Vec::new();
        for obj in self.objs(args, i, "BRepBodies")? {
            match obj {
                Obj::Body(_, id) if self.home(&id) == component => out.push(id.to_string()),
                Obj::Body(..) => return Err(needs_fusion("One feature on bodies of several components")),
                _ => return Err(args.wrong(i, "BRepBodies")),
            }
        }
        Ok(out)
    }

    /// The operation of an extrusion or a revolution in a component, and that component if it has to make one
    /// of its own.
    fn operation_from(&self, args: &Args, i: usize, component: &str) -> Got<(Operation, Option<String>)> {
        match args.index(i) {
            Ok(4) => Ok((Operation::New, Some(component.to_owned()))),
            _ => Ok((self.operation(args, i)?, None)),
        }
    }

    fn operation(&self, args: &Args, i: usize) -> Got<Operation> {
        match args.index(i)? {
            0 => Ok(Operation::Join),
            1 => Ok(Operation::Cut),
            2 => Ok(Operation::Intersect),
            3 => Ok(Operation::New),
            4 => Err(needs_fusion("A feature that makes its own component").hint(
                "Make the component first, with occurrences.addNewComponent(transform), and add the feature in it.",
            )),
            _ => Err(args.wrong(i, "one of adsk.fusion.FeatureOperations")),
        }
    }

    pub fn axis_ref(&mut self, args: &Args, i: usize, component: &str) -> Got<AxisRef> {
        let wanted = "a construction axis, a sketch line, a straight edge or a round face";
        let other = || needs_fusion("An axis that belongs to another component");
        match self.obj(args, i, wanted)? {
            Obj::OriginAxis(c, name) if c == component => Ok(AxisRef::Origin(name.to_owned())),
            Obj::SketchCurve(s, id) if self.component_of(&s) == component => {
                match self.sketch(&s)?.curve(&id).map(|c| &c.shape) {
                    Some(Shape::Line { .. }) => Ok(AxisRef::Line([s, id])),
                    _ => Err(args.wrong(i, wanted)),
                }
            }
            Obj::Edge(site, e) if self.home(&site.body) == component => {
                let (site, e) = self.current_edge(&site, e)?;
                Ok(AxisRef::Edge(self.edge_of(&site, e)))
            }
            Obj::Face(site, f) if self.home(&site.body) == component => {
                let (site, f) = self.current_face(&site, f)?;
                Ok(AxisRef::Face(self.face_of(&site, f)))
            }
            Obj::Axis(id) if self.component_of(&id) == component => Ok(AxisRef::Feature(id)),
            Obj::OriginAxis(..) | Obj::Axis(_) | Obj::SketchCurve(..) | Obj::Edge(..) | Obj::Face(..) => Err(other()),
            _ => Err(args.wrong(i, wanted)),
        }
    }

    /// Fusion turns a pattern about a round edge, but not a profile.
    fn revolve_axis(&mut self, args: &Args, i: usize, component: &str) -> Got<AxisRef> {
        if let Obj::Edge(site, e) = self.obj(args, i, "an axis")?
            && !matches!(site.brep.edges[e].curve, EdgeCurve::Line)
        {
            return Err(Failure::new("MODEL_ERROR", "Not a valid axis: a revolve does not go about a round edge.")
                .hint("Take the round face beside it, or a construction axis."));
        }
        self.axis_ref(args, i, component)
    }

    /// What a row of a pattern goes along. Fusion takes nothing round for it.
    fn row_axis(&mut self, args: &Args, i: usize, component: &str) -> Got<AxisRef> {
        let wanted = "a construction axis, a sketch line or a straight edge";
        match self.obj(args, i, wanted)? {
            Obj::Face(..) => Err(args.wrong(i, wanted)),
            Obj::Edge(site, e) => {
                let (site, e) = self.current_edge(&site, e)?;
                let straight = matches!(site.brep.edges[e].curve, EdgeCurve::Line);
                if straight { self.axis_ref(args, i, component) } else { Err(args.wrong(i, wanted)) }
            }
            _ => self.axis_ref(args, i, component),
        }
    }

    fn edge_refs(&mut self, args: &Args, i: usize, component: &str) -> Got<Vec<EdgeRef>> {
        let wanted = "an ObjectCollection of edges";
        let mut out: Vec<EdgeRef> = Vec::new();
        for obj in self.objs(args, i, wanted)? {
            let (site, edges) = match obj {
                Obj::Edge(site, e) => {
                    let (site, e) = self.current_edge(&site, e)?;
                    (site, vec![e])
                }
                // A face stands for all the edges round it.
                Obj::Face(site, f) => {
                    let (site, f) = self.current_face(&site, f)?;
                    let edges = site.brep.faces[f].loops.iter().flatten().map(|(e, _)| *e as usize).collect();
                    (site, edges)
                }
                Obj::Feature(_) => return Err(needs_fusion("Picking all the edges of a feature")),
                _ => return Err(args.wrong(i, wanted)),
            };
            if self.home(&site.body) != component {
                return Err(args.wrong(i, "edges in the component the feature is in"));
            }
            for e in edges {
                let edge = self.edge_of(&site, e);
                if !out.contains(&edge) {
                    out.push(edge);
                }
            }
        }
        if out.is_empty() { Err(args.wrong(i, wanted)) } else { Ok(out) }
    }

    /// The curves an argument names to sweep along, with those one curve leads to if it is a chain.
    fn new_path(&mut self, args: &Args, component: &str) -> Got<Obj> {
        let wanted = "a sketch curve or an edge of the same component, or an ObjectCollection of them";
        // Fusion follows a curve, and takes a collection as it is, whatever it is told.
        let objs = self.objs(args, 0, wanted)?;
        let one = matches!(args.get(0), Some(Value::Object(o)) if !matches!(self.at(o.handle), Ok(Obj::Group(_) | Obj::List(_))));
        let chain = one && args.flag(1, true);
        let mut path: Vec<PathRef> = Vec::new();
        for obj in objs {
            let more = match obj {
                Obj::SketchCurve(s, id) if self.component_of(&s) == component => {
                    let ids = if chain { self.chained(&s, &id)? } else { vec![id] };
                    ids.into_iter().map(|id| PathRef::Curve([s.clone(), id])).collect()
                }
                Obj::Edge(site, e) if self.home(&site.body) == component => {
                    let (site, e) = self.current_edge(&site, e)?;
                    let edges = if chain { tangent_chain(&site.brep, &[e as u32]) } else { vec![e as u32] };
                    edges.into_iter().map(|e| PathRef::Edge(self.edge_of(&site, e as usize))).collect::<Vec<_>>()
                }
                Obj::SketchCurve(..) | Obj::Edge(..) => {
                    return Err(needs_fusion("A path along a curve of another component"));
                }
                _ => return Err(args.wrong(0, wanted)),
            };
            for r in more {
                if !path.contains(&r) {
                    path.push(r);
                }
            }
        }
        let closed = self.model.closes(component, &path).map_err(failure)?;
        Ok(Obj::SweepPath(component.to_owned(), path.into(), closed))
    }

    /// A curve of a sketch and those that follow on it, in order. They follow on each other where they
    /// share a point, and until a point where more than one goes on.
    pub fn chained(&self, sketch: &str, id: &str) -> Got<Vec<String>> {
        let drawing = self.sketch(sketch)?;
        let ends = |id: &str| drawing.curve(id)?.shape.ends();
        let mut out = vec![id.to_owned()];
        let Some(own) = ends(id) else { return Ok(out) };
        for end in [1, 0] {
            let (mut at, mut by) = (own[end], id);
            loop {
                // Also one that is in the chain already counts: there it comes back to itself.
                let next = drawing.curves.iter().filter(|c| !c.construction && c.id != by);
                let next: Vec<_> =
                    next.filter_map(|c| Some((&c.id, ends(&c.id)?))).filter(|(_, ends)| ends.contains(&at)).collect();
                let [(id, [start, end_of])] = next[..] else { break };
                if out.contains(id) {
                    break;
                }
                (at, by) = (if start == at { end_of } else { start }, id);
                let place = if end == 1 { out.len() } else { 0 };
                out.insert(place, id.clone());
            }
        }
        Ok(out)
    }

    fn path_refs(&self, args: &Args, i: usize, component: &str) -> Got<Vec<PathRef>> {
        let wanted = "a Path of the same component, as features.createPath makes";
        match self.obj(args, i, wanted)? {
            Obj::SweepPath(c, path, _) if c == component => Ok(path.to_vec()),
            _ => Err(args.wrong(i, wanted)),
        }
    }

    pub fn plane_arg(&mut self, args: &Args, i: usize, component: &str) -> Got<PlaneRef> {
        let wanted = "a flat face or a construction plane";
        let obj = self.obj(args, i, wanted)?;
        self.plane_ref(&obj, component).unwrap_or_else(|| Err(args.wrong(i, wanted)))
    }

    /// What a mirror or pattern is to repeat.
    fn repeated(&mut self, args: &Args, i: usize, component: &str) -> Got<Repeated> {
        let wanted = "an ObjectCollection of either bodies, features or occurrences";
        let (mut bodies, mut features, mut parts) = (Vec::new(), Vec::new(), Vec::new());
        for obj in self.objs(args, i, wanted)? {
            match obj {
                Obj::Body(_, id) if self.home(&id) == component => bodies.push(id.to_string()),
                Obj::Feature(id) if self.component_of(&id) == component => features.push(id),
                Obj::Body(..) | Obj::Feature(_) => {
                    return Err(needs_fusion("Repeating something of another component"));
                }
                Obj::Face(..) => return Err(needs_fusion("Repeating faces")),
                Obj::Occurrence(path) => match &*path {
                    [id] if id.contains(':') => {
                        return Err(needs_fusion("Repeating a part that a pattern made")
                            .hint("Give that pattern more of them, or repeat the first part again."));
                    }
                    [id] if self.component_of(id) == component => parts.push(id.clone()),
                    _ => return Err(needs_fusion("Repeating something of another component")),
                },
                _ => return Err(args.wrong(i, wanted)),
            }
        }
        match (bodies.is_empty(), features.is_empty(), parts.is_empty()) {
            (false, true, true) => Ok(Repeated::Bodies(bodies)),
            (true, false, true) => Ok(Repeated::Features(features)),
            (true, true, false) => Ok(Repeated::Occurrences(parts)),
            _ => Err(args.wrong(i, wanted)),
        }
    }

    pub(crate) fn new_extent(&mut self, class: &mahito_script::Class, args: &Args) -> Got<Option<Value>> {
        let length = || {
            self.quantity(args, 0, Kind::Length)?;
            Ok::<_, Failure>(args.get(0).cloned().unwrap_or(Value::Null))
        };
        let given = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
        let made = match class.name.as_str() {
            "ToEntityExtentDefinition" => {
                self.target(args, 0, None)?;
                let chained = args.flag(1, false);
                ExtentIn::To { entity: given(0), offset: given(2), chained, last: false, hint: None, went: None }
            }
            "FromEntityStartDefinition" => {
                self.target(args, 0, None)?;
                ExtentIn::At { entity: given(0), offset: given(1) }
            }
            "DistanceExtentDefinition" => ExtentIn::Distance(length()?),
            "OffsetStartDefinition" => ExtentIn::From(length()?),
            "ProfilePlaneStartDefinition" => ExtentIn::AtProfile,
            _ => ExtentIn::All { back: false },
        };
        Ok(Some(self.put(Obj::Extent(made))))
    }

    /// What something goes up to or starts from. It has to be of the component, if one is given.
    fn target(&mut self, args: &Args, i: usize, component: Option<&str>) -> Got<Target> {
        let wanted = "a ConstructionPlane, a BRepFace, a BRepBody or a BRepVertex";
        let obj = self.obj(args, i, wanted)?;
        let home = match &obj {
            Obj::Vertex(site, _) | Obj::Face(site, _) => self.home(&site.body),
            Obj::Body(_, id) => self.home(id),
            Obj::OriginPlane(c, _) => c.clone(),
            Obj::Plane(id) => self.component_of(id),
            _ => return Err(args.wrong(i, wanted)),
        };
        let away = component.is_some_and(|c| c != home);
        if away && matches!(obj, Obj::Vertex(..) | Obj::Body(..)) {
            return Err(needs_fusion("Building on something that belongs to another component"));
        }
        if let Obj::Body(_, id) = &obj {
            return Ok(Target::Body(id.to_string()));
        }
        if let Obj::Face(site, f) = &obj
            && !away
        {
            // A round one as well.
            let (site, f) = self.current_face(site, *f)?;
            return Ok(Target::Face(self.face_of(&site, f)));
        }
        if let Obj::Vertex(site, v) = &obj {
            let (site, v) = self.current_vertex(site, *v)?;
            return Ok(Target::Vertex(self.vertex_of(&site, v)?));
        }
        let plane = self.plane_ref(&obj, component.unwrap_or(&home)).unwrap_or_else(|| Err(args.wrong(i, wanted)))?;
        Ok(if let PlaneRef::Face(face) = plane { Target::Face(face) } else { Target::Plane(plane) })
    }

    fn until(&mut self, entity: &Value, offset: &Value, component: &str) -> Got<Box<Until>> {
        let names = ["entity".to_owned(), "offset".to_owned()];
        let list = vec![entity.clone(), offset.clone()];
        let args = Args { what: "ToEntityExtentDefinition.create".into(), names: &names, list };
        let offset = if args.get(1).is_some() { self.quantity(&args, 1, Kind::Length)? } else { plain("0.00 mm") };
        let what = self.target(&args, 0, Some(component))?;
        Ok(Box::new(Until { what, offset, chained: false, last: false, hint: None }))
    }

    fn target_obj(&mut self, what: &Target, component: &str) -> Value {
        let found = match what {
            Target::Plane(plane) => self.plane_obj(plane, component),
            Target::Face(face) => self.face_obj(face, component),
            Target::Body(id) => self.model.body(id).map(|_| Obj::Body(no_path(), id.as_str().into())),
            Target::Vertex(vertex) => {
                let bodies = self.model.bodies().iter().filter(|b| b.component == component);
                let found = find_vertex(bodies, vertex).map(|(body, v, _)| (body.id.clone(), v));
                found.and_then(|(id, v)| Some(Obj::Vertex(self.site(&no_path(), &id).ok()?, v)))
            }
        };
        found.map_or(Value::Null, |obj| self.put(obj))
    }

    /// Where an extrusion begins, or none for at its profile.
    fn start(&mut self, args: &Args, i: usize, component: &str) -> Got<Option<Start>> {
        let wanted = "an OffsetStartDefinition, a FromEntityStartDefinition or a ProfilePlaneStartDefinition";
        match self.obj(args, i, wanted)? {
            Obj::Extent(ExtentIn::AtProfile) => Ok(None),
            Obj::Extent(ExtentIn::From(value)) => {
                let names = ["offset".to_owned()];
                let args = Args { what: "OffsetStartDefinition.create".into(), names: &names, list: vec![value] };
                Ok(Some(Start::Offset(self.quantity(&args, 0, Kind::Length)?)))
            }
            Obj::Extent(ExtentIn::At { entity, offset }) => {
                let until = self.until(&entity, &offset, component)?;
                if matches!(until.what, Target::Vertex(_) | Target::Body(_)) {
                    let why = "An extrusion starts from a plane or a face, not a vertex or a body.";
                    return Err(Failure::new("MODEL_ERROR", why));
                }
                Ok(Some(Start::On(until)))
            }
            _ => Err(args.wrong(i, wanted)),
        }
    }

    pub(crate) fn set_extent(&mut self, handle: u32, obj: Obj, prop: &str, args: &Args) -> Got<bool> {
        let Obj::Extent(ExtentIn::To { entity, offset, chained, mut last, mut hint, went }) = obj else {
            return Ok(false);
        };
        if went.is_some() {
            return Err(needs_fusion("Changing which surface an extrusion goes up to, once it is made,"));
        }
        match prop {
            "isMinimumSolution" => last = !args.flag(0, true),
            "directionHint" => hint = if args.get(0).is_some() { Some(self.vector(args, 0)?.unit()) } else { None },
            _ => return Ok(false),
        }
        self.replace(handle, Obj::Extent(ExtentIn::To { entity, offset, chained, last, hint, went }));
        Ok(true)
    }

    fn wall(&self, args: &Args, i: usize) -> Got<Wall> {
        let place = match args.index(i)? {
            0 => Place::Inside,
            1 => Place::Centre,
            2 => Place::Outside,
            _ => return Err(args.wrong(i, "one of adsk.fusion.ThinExtrudeWallLocation")),
        };
        Ok(Wall { place, thickness: self.quantity(args, i + 1, Kind::Length)? })
    }

    fn far(&mut self, args: &Args, i: usize, component: &str) -> Got<Far> {
        match self.obj(args, i, "an ExtentDefinition")? {
            Obj::Extent(ExtentIn::All { .. }) => Ok(Far::All {}),
            Obj::Extent(ExtentIn::To { entity, offset, chained, last, hint, went: _ }) => {
                let hint = hint.map(V3::array);
                // Only a face is a part of something more.
                let until = self.until(&entity, &offset, component)?;
                let chained = chained && matches!(until.what, Target::Face(_));
                Ok(Far::To(Box::new(Until { chained, last, hint, ..*until })))
            }
            Obj::Extent(ExtentIn::Distance(value)) => {
                let names = ["distance".to_owned()];
                let args = Args { what: "DistanceExtentDefinition.create".into(), names: &names, list: vec![value] };
                Ok(Far::Distance(self.quantity(&args, 0, Kind::Length)?))
            }
            Obj::Extent(_) => {
                Err(args
                    .wrong(i, "a DistanceExtentDefinition, a ToEntityExtentDefinition or a ThroughAllExtentDefinition"))
            }
            _ => Err(args.wrong(i, "an ExtentDefinition")),
        }
    }

    // --- objects for references ------------------------------------------------------------

    /// The bodies whose faces a feature made new bodies of: Fusion counts them among its bodies.
    fn lent(&self, id: &str) -> Vec<String> {
        let Some(feature) = self.model.doc.feature(id) else { return Vec::new() };
        let faces = match &feature.what {
            What::Extrude(e) if e.operation == Operation::New => &e.faces,
            What::Revolve(r) if r.operation == Operation::New => &r.faces,
            _ => return Vec::new(),
        };
        // Into a new component: nobody has looked.
        if feature.component != feature.home() {
            return Vec::new();
        }
        let bodies = || self.model.bodies().iter().filter(|b| b.component == feature.component);
        let mut ids: Vec<String> = Vec::new();
        for (body, _) in faces.iter().filter_map(|area| find_face(bodies(), &area.face)) {
            if !ids.contains(&body.id) {
                ids.push(body.id.clone());
            }
        }
        ids
    }

    pub fn face_obj(&mut self, r: &FaceRef, component: &str) -> Option<Obj> {
        let bodies = self.model.bodies().iter().filter(|b| b.component == component);
        let (body, f) = find_face(bodies, r)?;
        let id = body.id.clone();
        self.site(&no_path(), &id).ok().map(|site| Obj::Face(site, f))
    }

    pub fn edge_obj(&mut self, r: &EdgeRef, component: &str) -> Option<Obj> {
        let bodies = self.model.bodies().iter().filter(|b| b.component == component);
        let (body, e) = find_edge(bodies, r)?;
        let id = body.id.clone();
        self.site(&no_path(), &id).ok().map(|site| Obj::Edge(site, e))
    }

    pub fn axis_obj(&mut self, axis: &AxisRef, component: &str) -> Option<Obj> {
        match axis {
            AxisRef::Origin(name) => {
                let name = ["X", "Y", "Z"].into_iter().find(|n| n == name)?;
                Some(Obj::OriginAxis(component.to_owned(), name))
            }
            AxisRef::Line([s, id]) => Some(Obj::SketchCurve(s.clone(), id.clone())),
            AxisRef::Edge(r) => self.edge_obj(r, component),
            AxisRef::Face(r) => self.face_obj(r, component),
            AxisRef::Feature(id) => Some(Obj::Axis(id.clone())),
        }
    }

    fn profiles_of(&mut self, refs: &[ProfileRef]) -> Got<Vec<Obj>> {
        let mut out = Vec::new();
        for (r, (whole, _)) in refs.iter().zip(self.model.meant(refs).map_err(failure)?) {
            let pieces = self.found(&r.sketch)?.into_iter().filter(|f| whole.iter().any(|w| w.covers(f)));
            out.extend(pieces.map(|f| Obj::Profile(r.sketch.clone(), f)));
        }
        Ok(out)
    }

    /// Profiles as an array, which is how sheet metal has them.
    pub fn profile_list(&mut self, refs: &[ProfileRef]) -> Got<Value> {
        let list = self.profiles_of(refs)?;
        Ok(self.put_all(list))
    }

    pub fn profile_obj(&mut self, refs: &[ProfileRef], faces: &[Area], component: &str) -> Got<Value> {
        let mut out = self.profiles_of(refs)?;
        out.extend(faces.iter().filter_map(|area| self.face_obj(&area.face, component)));
        match <[Obj; 1]>::try_from(out) {
            Ok([one]) => Ok(self.put(one)),
            Err(out) => Ok(self.fixed("core.ObjectCollection", out)),
        }
    }

    pub fn parameter(&mut self, q: &Quantity) -> Value {
        self.put(Obj::ModelParameter(q.name.clone()))
    }

    pub fn bodies_of<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>) -> Value {
        let ids: Vec<&String> = ids.into_iter().filter(|id| self.model.body(id).is_some()).collect();
        let list = ids.into_iter().map(|id| Obj::Body(no_path(), id.as_str().into())).collect();
        self.fixed("fusion.BRepBodies", list)
    }

    /// The faces a feature left that are still there, by how their labels begin.
    fn faces_named(&mut self, feature: &str, which: impl Fn(&str) -> bool) -> Got<Value> {
        let list = self.faces_of(feature, which)?;
        Ok(self.fixed("fusion.BRepFaces", list))
    }

    // --- reading ---------------------------------------------------------------------------

    pub(crate) fn get_feature(&mut self, handle: u32, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        match obj {
            Obj::List(List::Features(component, None)) => {
                let class = KINDS.iter().find(|k| {
                    let name = k.0.trim_start_matches("fusion.");
                    prop.len() == name.len() && prop[1..] == name[1..]
                });
                Ok(class.map(|k| self.put(Obj::List(List::Features(component.clone(), Some(k.0))))))
            }
            Obj::Input(input) => Ok(match prop {
                "holeTapType" => Some(if input.given.contains_key("threadInfo") { 2.0 } else { 0.0 }.into()),
                "edgeSetInputs" | "chamferEdgeSets" => Some(self.put(Obj::EdgeSets(handle))),
                "jointMotion" => Some(self.put(Obj::Motion(crate::assembly::MotionOf::Input(handle)))),
                "loftSections" => Some(self.put(Obj::LoftSections(LoftOf::Input(handle)))),
                "centerLineOrRails" => Some(self.put(Obj::LoftRails)),
                _ => Some(input.given.get(prop).cloned().unwrap_or(match prop {
                    "isSolid" | "isTangentChain" | "isRollingBallCorner" | "isRightHanded" => true.into(),
                    "isFlipped" | "isKeepToolBodies" | "isSymmetric" | "isModeled" | "isClosed" => false.into(),
                    "isFullLength" => (input.class == "fusion.ThreadFeatureInput").into(),
                    "threadLocation" | "orientation" => 0.0.into(),
                    _ => Value::Null,
                })),
            }),
            Obj::EdgeSets(input) => Ok(match (self.at(*input)?, prop) {
                (Obj::Input(input), "count") => Some((input.sets.len() as f64).into()),
                _ => None,
            }),
            Obj::EdgeSet(id, i) => {
                let Some(set) = self.edge_sets(id).get(*i).cloned() else { return Ok(None) };
                Ok(match (prop, &set.second) {
                    ("radius" | "distance" | "distanceOne", _) => Some(self.parameter(&set.size)),
                    ("distanceTwo", Some(second)) => Some(self.parameter(second)),
                    ("isTangentChain", _) => Some(set.chain.into()),
                    ("edges", _) => {
                        // Those that are still there: the feature itself usually took them away.
                        let component = self.component_of(id);
                        let edges = set.edges.iter().filter_map(|r| self.edge_obj(r, &component)).collect();
                        Some(self.fixed("core.ObjectCollection", edges))
                    }
                    _ => None,
                })
            }
            Obj::Extent(extent) => Ok(match (extent, prop) {
                (ExtentIn::Distance(v), "distance")
                | (ExtentIn::Symmetric { distance: v, .. }, "distance")
                | (ExtentIn::Symmetric { taper: v, .. }, "taperAngle")
                | (ExtentIn::Angle { angle: v, .. }, "angle")
                | (ExtentIn::Angles { one: v, .. }, "angleOne")
                | (ExtentIn::Angles { two: v, .. }, "angleTwo")
                | (ExtentIn::From(v) | ExtentIn::At { offset: v, .. } | ExtentIn::To { offset: v, .. }, "offset")
                | (ExtentIn::At { entity: v, .. } | ExtentIn::To { entity: v, .. }, "entity") => Some(v.clone()),
                (ExtentIn::Until(v), "toEntity") => Some(v.clone()),
                (ExtentIn::Until(_), "matchShape") => Some(false.into()),
                (ExtentIn::To { chained, .. }, "isChained") => Some((*chained).into()),
                (ExtentIn::To { last, .. }, "isMinimumSolution") => Some((!last).into()),
                (ExtentIn::To { hint, went, .. }, "directionHint") => {
                    let hint = went.or(*hint);
                    Some(hint.map_or(Value::Null, |hint| self.put(Obj::Vector(hint))))
                }
                (ExtentIn::All { back }, "isPositiveDirection") => Some((!back).into()),
                (ExtentIn::Symmetric { full, .. }, "isFullLength") => Some((*full).into()),
                (ExtentIn::Angle { symmetric, .. }, "isSymmetric") => Some((*symmetric).into()),
                _ => None,
            }),
            Obj::HolePoints(id) => {
                let Some(What::Hole(hole)) = self.model.doc.feature(id).map(|f| f.what.clone()) else {
                    return Ok(None);
                };
                let points = hole.points.iter().map(|p| Obj::SketchPoint(hole.sketch.clone(), p.clone())).collect();
                Ok((prop == "sketchPoints").then(|| self.fixed("core.ObjectCollection", points)))
            }
            Obj::SweepPath(_, path, closed) => Ok(match prop {
                "count" => Some((path.len() as f64).into()),
                "isClosed" => Some((*closed).into()),
                _ => None,
            }),
            Obj::PathEntity(component, r) if prop == "entity" => {
                let entity = match r {
                    PathRef::Curve([sketch, curve]) => Some(Obj::SketchCurve(sketch.clone(), curve.clone())),
                    PathRef::Edge(edge) => self.edge_obj(edge, component),
                };
                Ok(Some(entity.map_or(Value::Null, |e| self.put(e))))
            }
            Obj::Feature(id) => self.get_feature_itself(id, prop),
            _ => Ok(None),
        }
    }

    /// What every feature and joint has.
    pub fn get_common(&mut self, id: &str, prop: &str) -> Got<Option<Value>> {
        let gone = || Failure::new("LOST_REFERENCE", "The feature is no longer in the design.");
        let feature = self.model.doc.feature(id).ok_or_else(gone)?;
        let suppressed = feature.suppressed;
        let made = match prop {
            "name" => return Ok(Some(self.model.doc.feature_name(feature).into())),
            "isSuppressed" => return Ok(Some(suppressed.into())),
            "healthState" => return Ok(Some(self.health(id).0.into())),
            "errorOrWarningMessage" => return Ok(Some(self.health(id).1.into())),
            "parentComponent" => Obj::Component(feature.component.clone()),
            "timelineObject" => Obj::TimelineItem(id.to_owned()),
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    fn get_feature_itself(&mut self, id: &str, prop: &str) -> Got<Option<Value>> {
        if let Some(value) = self.get_common(id, prop)? {
            return Ok(Some(value));
        }
        if let Some(What::Thread(_)) = self.model.doc.feature(id).map(|f| &f.what)
            && let Some(value) = self.get_thread(&Obj::Feature(id.to_owned()), prop)?
        {
            return Ok(Some(value));
        }
        match prop {
            "bodies" => {
                let mut ids = self.model.output(id).map(|o| o.bodies.clone()).unwrap_or_default();
                ids.extend(self.lent(id).into_iter().filter(|b| !ids.contains(b)).collect::<Vec<_>>());
                return Ok(Some(self.bodies_of(&ids)));
            }
            "faces" => return self.faces_named(id, |_| true).map(Some),
            "startFaces" => return self.faces_named(id, |l| l == "start").map(Some),
            "endFaces" => return self.faces_named(id, |l| l == "end").map(Some),
            "sideFaces" => {
                let hole = self.feature_class(id) == "fusion.HoleFeature";
                let begin = if hole { "wall:" } else { "side:" };
                return self.faces_named(id, |l| l.starts_with(begin) && !l.contains('#')).map(Some);
            }
            _ => {}
        }
        let Some((component, what)) = self.model.doc.feature(id).map(|f| (f.home().to_owned(), f.what.clone())) else {
            return Ok(None);
        };
        let operation = |o: Operation| {
            Some(Value::Num(match o {
                Operation::Join => 0.0,
                Operation::Cut => 1.0,
                Operation::Intersect => 2.0,
                Operation::New => 3.0,
            }))
        };
        let or_null = |state: &mut State, obj: Option<Obj>| Some(obj.map_or(Value::Null, |o| state.put(o)));
        Ok(match (&what, prop) {
            (What::Extrude(e), _) => match prop {
                "profile" => match &e.open {
                    // Fusion takes an open profile for it, and gives it back as a path.
                    Some(Line { sketch, curves }) => {
                        let path = curves.iter().map(|c| PathRef::Curve([sketch.clone(), c.clone()])).collect();
                        Some(self.put(Obj::SweepPath(component, path, false)))
                    }
                    None => Some(self.profile_obj(&e.profiles, &e.faces, &component)?),
                },
                "isThinExtrude" => Some(e.thin.is_some().into()),
                "thinExtrudeWallLocationOne" | "thinExtrudeWallLocationTwo" => {
                    let wall = e.thin.as_ref();
                    let wall =
                        if prop.ends_with("One") { wall.map(|t| &t.one) } else { wall.and_then(|t| t.two.as_ref()) };
                    Some(
                        match wall.map(|w| w.place) {
                            None | Some(Place::Inside) => 0.0,
                            Some(Place::Centre) => 1.0,
                            Some(Place::Outside) => 2.0,
                        }
                        .into(),
                    )
                }
                "thinExtrudeWallThicknessOne" => {
                    Some(e.thin.as_ref().map_or(Value::Null, |t| self.parameter(&t.one.thickness)))
                }
                "thinExtrudeWallThicknessTwo" => {
                    let two = e.thin.as_ref().and_then(|t| t.two.as_ref());
                    Some(two.map_or(Value::Null, |w| self.parameter(&w.thickness)))
                }
                "operation" => operation(e.operation),
                "participantBodies" => Some(self.bodies_of(&self.model.listed(id))),
                "startExtent" => {
                    let start = match &e.start {
                        Some(Start::Offset(offset)) => ExtentIn::From(self.parameter(offset)),
                        Some(Start::On(until)) => ExtentIn::At {
                            entity: self.target_obj(&until.what, &component),
                            offset: self.parameter(&until.offset),
                        },
                        None => ExtentIn::AtProfile,
                    };
                    Some(self.put(Obj::Extent(start)))
                }
                "extentType" => Some(
                    match e.extent {
                        Extent::Sides { .. } | Extent::All { direction: Direction::Both } => 1.0,
                        Extent::Symmetric { .. } => 2.0,
                        _ => 0.0,
                    }
                    .into(),
                ),
                "hasTwoExtents" => {
                    Some(matches!(e.extent, Extent::Sides { .. } | Extent::All { direction: Direction::Both }).into())
                }
                _ => {
                    let (one, two, tapers) = match &e.extent {
                        Extent::Distance { distance, taper } => {
                            (Some(Far::Distance(distance.clone())), None, [Some(taper), None])
                        }
                        Extent::To { until, taper } => (Some(Far::To(until.clone())), None, [Some(taper), None]),
                        Extent::Symmetric { taper, .. } => (None, None, [Some(taper), None]),
                        Extent::Sides { one, two } => {
                            (Some(one.end.clone()), Some(two.end.clone()), [Some(&one.taper), Some(&two.taper)])
                        }
                        Extent::All { direction } => {
                            (Some(Far::All {}), (*direction == Direction::Both).then_some(Far::All {}), [None, None])
                        }
                    };
                    let back = matches!(e.extent, Extent::All { direction: Direction::Negative });
                    let extent = |state: &mut State, end: Option<Far>, second: bool| {
                        let Some(end) = end else { return Some(Value::Null) };
                        let extent = match end {
                            Far::To(until) => ExtentIn::To {
                                entity: state.target_obj(&until.what, &component),
                                offset: state.parameter(&until.offset),
                                chained: until.chained,
                                last: until.last,
                                hint: until.hint.map(V3::from),
                                went: state.model.way(id, second),
                            },
                            Far::Distance(q) => ExtentIn::Distance(state.parameter(&q)),
                            Far::All {} => ExtentIn::All { back },
                        };
                        Some(state.put(Obj::Extent(extent)))
                    };
                    match prop {
                        "extentOne" => extent(self, one, false),
                        "extentTwo" => extent(self, two, true),
                        "taperAngleOne" => Some(tapers[0].map_or(Value::Null, |q| self.parameter(q))),
                        "taperAngleTwo" => Some(tapers[1].map_or(Value::Null, |q| self.parameter(q))),
                        "symmetricExtent" => match &e.extent {
                            Extent::Symmetric { distance, taper, full } => {
                                let (distance, taper) = (self.parameter(distance), self.parameter(taper));
                                Some(self.put(Obj::Extent(ExtentIn::Symmetric { distance, taper, full: *full })))
                            }
                            _ => Some(Value::Null),
                        },
                        _ => None,
                    }
                }
            },
            (What::Revolve(r), "profile") => Some(self.profile_obj(&r.profiles, &r.faces, &component)?),
            (What::Revolve(r), "operation") => operation(r.operation),
            (What::Revolve(_), "participantBodies") => Some(self.bodies_of(&self.model.listed(id))),
            (What::Revolve(r), "axis") => {
                let axis = self.axis_obj(&r.axis, &component);
                or_null(self, axis)
            }
            (What::Revolve(r), "extentDefinition") => {
                let angle = self.parameter(&r.angle);
                let extent = match (&r.against, &r.to) {
                    (_, Some(to)) => ExtentIn::Until(self.target_obj(to, &component)),
                    (Some(against), _) => ExtentIn::Angles { one: angle, two: self.parameter(against) },
                    _ => ExtentIn::Angle { angle, symmetric: r.symmetric },
                };
                Some(self.put(Obj::Extent(extent)))
            }
            (What::Sweep(s), _) => match prop {
                "profile" => Some(self.profile_obj(&s.profiles, &[], &component)?),
                "path" => {
                    let closed = self.model.path_closes(id, &s.path).map_err(failure)?;
                    Some(self.put(Obj::SweepPath(component, s.path.clone().into(), closed)))
                }
                "operation" => operation(s.operation),
                "participantBodies" => Some(self.bodies_of(&self.model.listed(id))),
                "distanceOne" => Some(self.parameter(&s.one)),
                "distanceTwo" => Some(s.two.as_ref().map_or(Value::Null, |two| self.parameter(two))),
                "orientation" => Some(if s.parallel { 1.0 } else { 0.0 }.into()),
                "taperAngle" => Some(self.parameter(&s.taper)),
                "twistAngle" => Some(self.parameter(&s.twist)),
                _ => None,
            },
            (What::Loft(l), "operation") => operation(l.operation),
            (What::Loft(l), _) => return self.get_lofted(id, l, prop),
            (What::Hole(h), _) => {
                let of = |state: &mut State, q: Option<&Quantity>| Some(q.map_or(Value::Null, |q| state.parameter(q)));
                let (bore, sink) = match &h.head {
                    Some(Head::Counterbore { diameter, depth }) => ([Some(diameter), Some(depth)], [None, None]),
                    Some(Head::Countersink { diameter, angle }) => ([None, None], [Some(diameter), Some(angle)]),
                    None => ([None, None], [None, None]),
                };
                match prop {
                    "holeType" => Some(
                        match h.head {
                            None => 0.0,
                            Some(Head::Counterbore { .. }) => 1.0,
                            Some(Head::Countersink { .. }) => 2.0,
                        }
                        .into(),
                    ),
                    "holeDiameter" => Some(self.parameter(&h.diameter)),
                    "tipAngle" => Some(self.parameter(&h.tip)),
                    "counterboreDiameter" => of(self, bore[0]),
                    "counterboreDepth" => of(self, bore[1]),
                    "countersinkDiameter" => of(self, sink[0]),
                    "countersinkAngle" => of(self, sink[1]),
                    "extentDefinition" => {
                        let extent = match &h.depth {
                            Some(q) => ExtentIn::Distance(self.parameter(q)),
                            None => ExtentIn::All { back: false },
                        };
                        Some(self.put(Obj::Extent(extent)))
                    }
                    "holeTapType" => Some(if h.thread.is_some() { 2.0 } else { 0.0 }.into()),
                    "thread" | "tappedHoleInfo" if h.thread.is_none() => Some(Value::Null),
                    "thread" => Some(self.put(Obj::HoleThread(id.to_owned()))),
                    "tappedHoleInfo" => Some(self.put(Obj::ThreadInfo(Info::Of(id.to_owned())))),
                    "position" => {
                        let first = h.points.first().map(|p| Obj::SketchPoint(h.sketch.clone(), p.clone()));
                        first.map_or(Ok(None), |p| self.get_sketch(&p, "worldGeometry"))?
                    }
                    "holePositionDefinition" => Some(self.put(Obj::HolePoints(id.to_owned()))),
                    "participantBodies" => Some(self.bodies_of(&self.model.listed(id))),
                    _ => None,
                }
            }
            (What::Fillet(Fillet { sets }) | What::Chamfer(Chamfer { sets }), "edgeSets") => {
                let list = (0..sets.len()).map(|i| Obj::EdgeSet(id.to_owned(), i)).collect();
                let round = matches!(what, What::Fillet(_));
                Some(self.fixed(if round { "fusion.FilletEdgeSets" } else { "fusion.ChamferEdgeSets" }, list))
            }
            (What::Shell(s), "insideThickness") => Some(self.parameter(&s.thickness)),
            (What::Shell(s), "inputEntities") => {
                let faces = s.faces.iter().filter_map(|r| self.face_obj(r, &component)).collect::<Vec<_>>();
                let bodies = s.bodies.iter().map(|b| Obj::Body(no_path(), b.as_str().into()));
                let list = faces.into_iter().chain(bodies).collect();
                Some(self.fixed("core.ObjectCollection", list))
            }
            (What::Combine(c), "targetBody") => {
                let body = self.model.body(&c.target).map(|b| Obj::Body(no_path(), b.id.as_str().into()));
                or_null(self, body)
            }
            (What::Combine(c), "toolBodies") => Some(self.bodies_of(&c.tools)),
            (What::Combine(c), "operation") => operation(c.operation),
            (What::Combine(c), "isKeepToolBodies") => Some(c.keep.into()),
            (What::Mirror(Mirror { what, .. }), "inputEntities")
            | (What::Rectangular(Rectangular { what, .. }), "inputEntities")
            | (What::Circular(Circular { what, .. }), "inputEntities")
            | (What::Along(PathPattern { what, .. }), "inputEntities") => {
                let list = match what {
                    Repeated::Bodies(ids) => ids.iter().map(|b| Obj::Body(no_path(), b.as_str().into())).collect(),
                    Repeated::Features(ids) => ids.iter().map(|f| Obj::Feature(f.clone())).collect(),
                    Repeated::Occurrences(ids) => ids.iter().map(|o| Obj::Occurrence([o.clone()].into())).collect(),
                };
                Some(self.fixed("core.ObjectCollection", list))
            }
            (What::Mirror(m), "isCombine") => Some(m.combine.into()),
            (What::Mirror(m), "mirrorPlane") => {
                let plane = self.plane_obj(&m.plane, &component);
                or_null(self, plane)
            }
            (what @ (What::Rectangular(_) | What::Circular(_)), "suppressedElementsIds") => {
                self.left_out(what).map(|ids| Value::List(ids.into_iter().map(Value::Num).collect()))
            }
            (What::Rectangular(p), _) => {
                let two = p.two.as_ref();
                match prop {
                    "directionOneEntity" => {
                        let axis = self.axis_obj(&p.one.axis, &component);
                        or_null(self, axis)
                    }
                    "directionTwoEntity" => {
                        let axis = two.and_then(|row| self.axis_obj(&row.axis, &component));
                        or_null(self, axis)
                    }
                    "quantityOne" => Some(self.parameter(&p.one.count)),
                    "distanceOne" => Some(self.parameter(&p.one.distance)),
                    "quantityTwo" => Some(two.map_or(Value::Null, |row| self.parameter(&row.count))),
                    "distanceTwo" => Some(two.map_or(Value::Null, |row| self.parameter(&row.distance))),
                    "patternDistanceType" => Some(if p.whole { 0.0 } else { 1.0 }.into()),
                    "isSymmetricInDirectionOne" => Some(p.one.symmetric.into()),
                    "isSymmetricInDirectionTwo" => Some(two.is_some_and(|row| row.symmetric).into()),
                    _ => None,
                }
            }
            (What::Circular(p), "axis") => {
                let axis = self.axis_obj(&p.axis, &component);
                or_null(self, axis)
            }
            (What::Circular(p), "quantity") => Some(self.parameter(&p.count)),
            (What::Circular(p), "totalAngle") => Some(self.parameter(&p.angle)),
            (What::Circular(p), "isSymmetric") => Some(p.symmetric.into()),
            (What::Sheet(s), _) => self.get_sheet_feature(id, s, prop)?,
            (What::Along(p), _) => match prop {
                "path" => {
                    let closed = self.model.path_closes(id, &p.path).map_err(failure)?;
                    Some(self.put(Obj::SweepPath(component, p.path.clone().into(), closed)))
                }
                "quantity" => Some(self.parameter(&p.count)),
                "distance" => Some(self.parameter(&p.distance)),
                "patternDistanceType" => Some(if p.whole { 0.0 } else { 1.0 }.into()),
                "isSymmetric" => Some(p.symmetric.into()),
                "isOrientationAlongPath" => Some(p.turned.into()),
                _ => None,
            },
            _ => None,
        })
    }

    // --- writing ---------------------------------------------------------------------------

    pub(crate) fn set_feature(&mut self, handle: u32, obj: &Obj, prop: &str, args: &Args) -> Got<bool> {
        match (obj, prop) {
            (Obj::Feature(id) | Obj::Plane(id) | Obj::Axis(id) | Obj::Place(_, id), "name") => {
                self.rename_feature(id, args)
            }
            (Obj::OriginPlane(..) | Obj::OriginAxis(..) | Obj::OriginPoint(..), "name") => {
                Err(Failure::new("MODEL_ERROR", "What is at the origin keeps its name."))
            }
            (Obj::Feature(id), "isSuppressed") => {
                self.suppress(id, args.flag(0, false))?;
                Ok(true)
            }
            (Obj::Feature(id), "suppressedElementsIds") => self.leave_out(id, args).map(|()| true),
            (Obj::Input(input), _) => {
                // What is wrong is said now, and the value is kept as it was given.
                let c = input.component.clone();
                match prop {
                    "profile" if input.class == "fusion.SweepFeatureInput" => drop(self.profile_refs(args, 0, &c)?),
                    "profile" => drop(self.areas(args, 0, &c)?),
                    "operation"
                        if matches!(input.class, "fusion.ExtrudeFeatureInput" | "fusion.RevolveFeatureInput") =>
                    {
                        self.operation_from(args, 0, &c)?;
                    }
                    "operation" => drop(self.operation(args, 0)?),
                    "path" => drop(self.path_refs(args, 0, &c)?),
                    "startExtent" => drop(self.start(args, 0, &c)?),
                    "distanceOne" | "distanceTwo" if input.class == "fusion.SweepFeatureInput" => {
                        drop(self.quantity(args, 0, Kind::Scalar)?);
                    }
                    "taperAngle" | "twistAngle" if input.class == "fusion.SweepFeatureInput" => {
                        let angle = self.quantity(args, 0, Kind::Angle)?;
                        if self.model.evaluate(&angle.expression, Kind::Angle).map_err(failure)? != 0.0 {
                            let what =
                                if prop == "taperAngle" { "A sweep with a taper" } else { "A sweep with a twist" };
                            return Err(needs_fusion(what));
                        }
                    }
                    "orientation" if args.index(0)? > 1 => {
                        return Err(args.wrong(0, "one of adsk.fusion.SweepOrientationTypes"));
                    }
                    "guideRail" if args.get(0).is_some() => return Err(needs_fusion("A sweep with a guide rail")),
                    "guideSurfaces" if args.get(0).is_some() => {
                        return Err(needs_fusion("A sweep with a guide surface"));
                    }
                    "participantBodies" | "toolBodies" => drop(self.body_ids(args, 0, &c)?),
                    "targetBody" => drop(self.body_ids(args, 0, &c)?),
                    "axis" if input.class == "fusion.RevolveFeatureInput" => drop(self.revolve_axis(args, 0, &c)?),
                    "axis" => drop(self.axis_ref(args, 0, &c)?),
                    "mirrorPlane" => drop(self.plane_arg(args, 0, &c)?),
                    "taperAngle" | "tipAngle" | "totalAngle" | "angle" => drop(self.quantity(args, 0, Kind::Angle)?),
                    "insideThickness" | "distanceOne" | "offset" => drop(self.quantity(args, 0, Kind::Length)?),
                    "quantityOne" | "quantity" => drop(self.quantity(args, 0, Kind::Scalar)?),
                    "isSolid" if !args.flag(0, true) => return Err(needs_fusion("A surface body")),
                    "isModeled" if args.flag(0, false) => return Err(needs_fusion("A modelled thread")),
                    "inputCylindricalFaces" => drop(self.round_faces(args, 0, &c)?),
                    "threadInfo" => drop(self.thread_arg(args, 0)?),
                    "threadLength" | "threadOffset" => drop(self.quantity(args, 0, Kind::Length)?),
                    "threadLocation" if args.index(0)? > 1 => {
                        return Err(args.wrong(0, "one of adsk.fusion.ThreadLocations"));
                    }
                    "isFullLength" if input.class == "fusion.HoleFeatureInput" && !args.flag(0, true) => {
                        return Err(args.wrong(0, "true").hint("`setLengthAndOffset` makes it a part of the hole."));
                    }
                    "isRollingBallCorner" if !args.flag(0, true) => return Err(needs_fusion("A setback corner")),
                    _ => {}
                }
                if let Some(Obj::Input(input)) = self.objects.get_mut(handle as usize) {
                    input.given.insert(prop.to_owned(), args.get(0).cloned().unwrap_or(Value::Null));
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// How many a pattern has in its first direction and in its second, and how many of each come before the original.
    fn counts(&self, what: &What) -> Option<[[i64; 2]; 2]> {
        let count = |q: &Quantity| self.model.value(&q.name).map_or(1, |(n, _)| (n.round() as u32).max(1));
        let (one, two) = match what {
            What::Rectangular(p) => {
                let of = |row: &Row| [count(&row.count), row.before(count(&row.count))];
                (of(&p.one), p.two.as_ref().map_or([1, 0], of))
            }
            What::Circular(p) => ([count(&p.count), p.before(count(&p.count))], [1, 0]),
            _ => return None,
        };
        Some([one, two].map(|row| row.map(i64::from)))
    }

    /// The copies that a pattern leaves out, by Fusion's numbers: row after row, with the original among them.
    fn left_out(&self, what: &What) -> Option<Vec<f64>> {
        let [[n, before], [rows, below]] = self.counts(what)?;
        let without = match what {
            What::Rectangular(p) => p.without.clone(),
            What::Circular(p) => p.without.iter().map(|k| [*k, 0]).collect(),
            _ => return None,
        };
        let from_the_first = without.into_iter().map(|[k, l]| [k + before, l + below]);
        let there = from_the_first.filter(|[i, j]| (0..n).contains(i) && (0..rows).contains(j));
        let mut ids: Vec<i64> = there.map(|[i, j]| i + n * j).collect();
        ids.sort_unstable();
        Some(ids.into_iter().map(|id| id as f64).collect())
    }

    fn leave_out(&mut self, id: &str, args: &Args) -> Got<()> {
        let at = self.model.doc.position(id).unwrap_or_default();
        let counts = self.model.doc.feature(id).and_then(|f| self.counts(&f.what));
        let Some([[n, before], [rows, below]]) = counts else {
            return Err(needs_fusion("Leaving copies out of such a pattern"));
        };
        let wanted = "an array with the numbers of copies, counted from 0, row after row, without that of the original";
        let Some(Value::List(list)) = args.get(0) else { return Err(args.wrong(0, wanted)) };
        let mut without = Vec::new();
        for v in list {
            let Value::Num(v) = v else { return Err(args.wrong(0, wanted)) };
            let place = [*v as i64 % n - before, *v as i64 / n - below];
            if v.fract() != 0.0 || !(0.0..(n * rows) as f64).contains(v) || place == [0, 0] {
                return Err(args.wrong(0, wanted));
            }
            without.push(place);
        }
        if self.model.marker() != at {
            return Err(Failure::new("MODEL_ERROR", "What a pattern leaves out can only be changed from just before it.")
                .hint("Call `timelineObject.rollTo(true)` on the pattern first, and `design.timeline.moveToEnd()` afterwards."));
        }
        without.sort_unstable();
        without.dedup();
        self.change(at, |doc| {
            match doc.feature_mut(id).map(|f| &mut f.what) {
                Some(What::Rectangular(p)) => p.without = without,
                Some(What::Circular(p)) => p.without = without.into_iter().map(|[k, _]| k).collect(),
                _ => {}
            }
            Ok(())
        })
    }

    /// What Fusion can put together otherwise for a copy of a feature than Mahito, which makes it anew where it is.
    fn made_anew(input: &Input, what: &Repeated) -> Got<()> {
        match input.given.get("patternComputeOption") {
            Some(Value::Num(how)) if *how != 2.0 && matches!(what, Repeated::Features(_)) => {
                Err(needs_fusion("A pattern or mirror of features that is not computed with AdjustPatternCompute")
                    .hint("Leave `patternComputeOption` as it is, for each copy to be made anew where it comes."))
            }
            _ => Ok(()),
        }
    }

    pub fn suppress(&mut self, id: &str, on: bool) -> Got<()> {
        let at = self.model.doc.position(id).unwrap_or_default();
        self.change(at, |doc| {
            if let Some(f) = doc.feature_mut(id) {
                f.suppressed = on;
            }
            Ok(())
        })
    }

    // --- calling ---------------------------------------------------------------------------

    pub(crate) fn call_feature(&mut self, handle: u32, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        match (obj, name) {
            (Obj::Feature(id) | Obj::Plane(id) | Obj::Axis(id) | Obj::Place(_, id), "deleteMe") => {
                self.delete_feature(&id.clone())
            }
            (Obj::OriginPlane(..) | Obj::OriginAxis(..) | Obj::OriginPoint(..), "deleteMe") => {
                Err(Failure::new("MODEL_ERROR", "What is at the origin cannot be deleted."))
            }
            (Obj::Place(..) | Obj::OriginPoint(..), "createForAssemblyContext") => {
                self.placed_point(obj, args).map(Some)
            }
            (Obj::List(list @ (List::Planes(_) | List::Axes(_) | List::Places(_))), _) => {
                self.call_construction(list, name, args)
            }
            (Obj::List(List::Features(c, None)), "createPath") => {
                let path = self.new_path(args, c)?;
                Ok(Some(self.put(path)))
            }
            (Obj::SweepPath(component, path, _), "item") => {
                let i = args.index(0)?;
                let past = || Failure::new("FUSION_ERROR", format!("{}: there is no item {i}.", args.what));
                let entity = path.get(i).cloned().ok_or_else(past)?;
                Ok(Some(self.put(Obj::PathEntity(component.clone(), entity))))
            }
            (Obj::List(List::Features(c, Some(class))), _) => {
                let Some(kind) = KINDS.iter().find(|k| k.0 == *class) else { return Ok(None) };
                self.call_kind(kind, c, name, args)
            }
            (Obj::Input(_) | Obj::EdgeSets(_), _) => {
                let at = if let Obj::EdgeSets(input) = obj { *input } else { handle };
                let Obj::Input(input) = self.at(at)?.clone() else { return Ok(None) };
                let mut input = *input;
                let done = self.call_input(&mut input, name, args)?;
                self.replace(at, Obj::Input(Box::new(input)));
                Ok(done.then_some(Value::Bool(true)))
            }
            _ => Ok(None),
        }
    }

    pub fn input(&self, args: &Args, class: &str) -> Got<Input> {
        let wanted = format!("what {} made", args.what.replace(".add", ".createInput"));
        match self.obj(args, 0, &wanted)? {
            Obj::Input(input) if input.class == class => Ok(*input),
            _ => Err(args.wrong(0, &wanted)),
        }
    }

    fn call_kind(
        &mut self,
        kind: &(&str, &str, &'static str, &str),
        c: &str,
        name: &str,
        args: &Args,
    ) -> Got<Option<Value>> {
        if name == "createThreadInfo" {
            return self.new_thread(args, 0).map(Some);
        }
        if name == "add" {
            let input = self.input(args, kind.2)?;
            let what = self.build(&input)?;
            let id = self.add_feature(c, what)?;
            return Ok(Some(self.put(Obj::Feature(id))));
        }
        let mut input = Input::new(kind.2, c);
        let mut keep = |prop: &str, i: usize| {
            input.given.insert(prop.to_owned(), args.get(i).cloned().unwrap_or(Value::Null));
        };
        match (kind.3, name) {
            ("Extrude", "createInput") => {
                self.areas(args, 0, c)?;
                self.operation_from(args, 1, c)?;
                keep("profile", 0);
                keep("operation", 1);
            }
            ("Extrude", "addSimple") => {
                let Drawn { profiles, faces, open } = self.areas(args, 0, c)?;
                if open.is_some() {
                    return Err(thin_only());
                }
                let distance = self.quantity(args, 1, Kind::Length)?;
                let (operation, home) = self.operation_from(args, 2, c)?;
                let extent = Extent::Distance { distance, taper: plain(ZERO) };
                let what = What::Extrude(Extrude {
                    home,
                    profiles,
                    faces,
                    open,
                    thin: None,
                    operation,
                    start: None,
                    extent,
                    bodies: None,
                    joined: true,
                    forward: true,
                });
                let id = self.add_feature(c, what)?;
                return Ok(Some(self.put(Obj::Feature(id))));
            }
            ("Revolve", "createInput") => {
                self.areas(args, 0, c)?;
                self.axis_ref(args, 1, c)?;
                self.operation_from(args, 2, c)?;
                keep("profile", 0);
                keep("axis", 1);
                keep("operation", 2);
            }
            ("Sweep", "createInput") => {
                self.profile_refs(args, 0, c)?;
                self.path_refs(args, 1, c)?;
                self.operation(args, 2)?;
                keep("profile", 0);
                keep("path", 1);
                keep("operation", 2);
            }
            ("Loft", "createInput") => {
                self.operation(args, 0)?;
                keep("operation", 0);
            }
            ("Hole", "createSimpleInput" | "createCounterboreInput" | "createCountersinkInput") => {
                self.quantity(args, 0, Kind::Length)?;
                keep("diameter", 0);
                input.head = match name {
                    "createCounterboreInput" => Some(Head::Counterbore {
                        diameter: self.quantity(args, 1, Kind::Length)?,
                        depth: self.quantity(args, 2, Kind::Length)?,
                    }),
                    "createCountersinkInput" => Some(Head::Countersink {
                        diameter: self.quantity(args, 1, Kind::Length)?,
                        angle: self.quantity(args, 2, Kind::Angle)?,
                    }),
                    _ => None,
                };
            }
            ("Thread", "createInput") => {
                self.round_faces(args, 0, c)?;
                self.thread_arg(args, 1)?;
                keep("inputCylindricalFaces", 0);
                keep("threadInfo", 1);
            }
            ("Fillet", "createInput") | ("Chamfer", "createInput2") => {}
            ("Chamfer", "createInput") => {
                self.edge_refs(args, 0, c)?;
                keep("edges", 0);
                input.given.insert("isTangentChain".into(), args.flag(1, true).into());
            }
            ("Shell", "createInput") => {
                keep("inputEntities", 0);
                input.given.insert("isTangentChain".into(), args.flag(1, true).into());
            }
            ("Combine", "createInput") => {
                self.body_ids(args, 0, c)?;
                self.body_ids(args, 1, c)?;
                keep("targetBody", 0);
                keep("toolBodies", 1);
                input.given.insert("operation".into(), 0.0.into());
            }
            ("Mirror", "createInput") => {
                self.repeated(args, 0, c)?;
                self.plane_arg(args, 1, c)?;
                keep("inputEntities", 0);
                keep("mirrorPlane", 1);
            }
            ("R-Pattern", "createInput") => {
                self.repeated(args, 0, c)?;
                self.row_axis(args, 1, c)?;
                self.quantity(args, 2, Kind::Scalar)?;
                self.quantity(args, 3, Kind::Length)?;
                keep("inputEntities", 0);
                keep("directionOneEntity", 1);
                keep("quantityOne", 2);
                keep("distanceOne", 3);
                keep("patternDistanceType", 4);
            }
            ("PathPattern", "createInput") => {
                self.repeated(args, 0, c)?;
                self.path_refs(args, 1, c)?;
                self.quantity(args, 2, Kind::Scalar)?;
                self.quantity(args, 3, Kind::Length)?;
                keep("inputEntities", 0);
                keep("path", 1);
                keep("quantity", 2);
                keep("distance", 3);
                keep("patternDistanceType", 4);
            }
            ("C-Pattern", "createInput") => {
                self.repeated(args, 0, c)?;
                self.axis_ref(args, 1, c)?;
                keep("inputEntities", 0);
                keep("axis", 1);
            }
            _ => return Ok(None),
        }
        Ok(Some(self.put(Obj::Input(Box::new(input)))))
    }

    /// Fills in an input. False when the method is not one of its own.
    fn call_input(&mut self, input: &mut Input, name: &str, args: &Args) -> Got<bool> {
        let direction = |i: usize| match args.index(i) {
            Ok(0) => Ok(Direction::Positive),
            Ok(1) => Ok(Direction::Negative),
            Ok(2) => Ok(Direction::Both),
            _ => Err(args.wrong(i, "one of adsk.fusion.ExtentDirections")),
        };
        let c = input.component.clone();
        match (input.class, name) {
            ("fusion.ConstructionPlaneInput" | "fusion.ConstructionAxisInput" | "fusion.ConstructionPointInput", _) => {
                let made = self.construction(input, name, args)?;
                input.made = made;
                return Ok(input.made.is_some());
            }
            ("fusion.ExtrudeFeatureInput", "setThinExtrude") => {
                let one = self.wall(args, 0)?;
                let two = if args.get(2).is_some() || args.get(3).is_some() { Some(self.wall(args, 2)?) } else { None };
                input.thin = Some(Thin { one, two });
            }
            ("fusion.ExtrudeFeatureInput", _) => {
                let mut taper = None;
                input.extent = Some(match name {
                    "setDistanceExtent" => {
                        let distance = self.quantity(args, 1, Kind::Length)?;
                        if args.flag(0, false) {
                            Extent::Symmetric { distance, taper: plain(ZERO), full: false }
                        } else {
                            Extent::Distance { distance, taper: plain(ZERO) }
                        }
                    }
                    "setSymmetricExtent" => {
                        taper = args.get(2).cloned();
                        Extent::Symmetric {
                            distance: self.quantity(args, 0, Kind::Length)?,
                            taper: self.taper(args, 2)?,
                            full: args.flag(1, false),
                        }
                    }
                    "setAllExtent" => match direction(0)? {
                        // Fusion takes this and then only goes against the normal.
                        Direction::Both => return Err(both_ways(args, 0)),
                        direction => Extent::All { direction },
                    },
                    "setOneSideExtent" => {
                        taper = args.get(2).cloned();
                        let turn = self.taper(args, 2)?;
                        match (self.far(args, 0, &c)?, direction(1)?) {
                            (_, Direction::Both) => return Err(both_ways(args, 1)),
                            // Which way that is does not depend on the direction.
                            (Far::To(until), _) => Extent::To { until, taper: turn },
                            (Far::All {}, Direction::Positive) => Extent::All { direction: Direction::Positive },
                            // Fusion takes this and then goes along the normal all the same.
                            (Far::All {}, Direction::Negative) => {
                                let wanted =
                                    "PositiveExtentDirection: Fusion ignores any other when going through everything";
                                return Err(args.wrong(1, wanted).hint(
                                    "Use `input.setAllExtent(adsk.fusion.ExtentDirections.NegativeExtentDirection)`.",
                                ));
                            }
                            (Far::Distance(distance), Direction::Positive) => {
                                Extent::Distance { distance, taper: turn }
                            }
                            (Far::Distance(distance), Direction::Negative) => {
                                Extent::Distance { distance: negated(distance), taper: turn }
                            }
                        }
                    }
                    "setTwoSidesExtent" => {
                        let mut side = |i: usize| {
                            let taper = self.taper(args, i + 2)?;
                            Ok::<_, Failure>(Side { end: self.far(args, i, &c)?, taper })
                        };
                        let (one, two) = (side(0)?, side(1)?);
                        let upright = |side: &Side| side.end == Far::All {} && side.taper.stays_zero();
                        if upright(&one) && upright(&two) {
                            Extent::All { direction: Direction::Both }
                        } else {
                            Extent::Sides { one, two }
                        }
                    }
                    "setTwoSidesDistanceExtent" => Extent::Sides {
                        one: Side { end: Far::Distance(self.quantity(args, 0, Kind::Length)?), taper: plain(ZERO) },
                        two: Side { end: Far::Distance(self.quantity(args, 1, Kind::Length)?), taper: plain(ZERO) },
                    },
                    _ => return Ok(false),
                });
                if let Some(taper) = taper {
                    input.given.insert("taperAngle".into(), taper);
                }
            }
            ("fusion.RevolveFeatureInput", "setAngleExtent") => {
                self.quantity(args, 1, Kind::Angle)?;
                input.given.insert("symmetric".into(), args.flag(0, false).into());
                input.given.insert("angle".into(), args.get(1).cloned().unwrap_or(Value::Null));
                input.given.remove("against");
                input.given.remove("to");
            }
            ("fusion.RevolveFeatureInput", "setTwoSideAngleExtent") => {
                for (i, prop) in ["angle", "against"].into_iter().enumerate() {
                    self.quantity(args, i, Kind::Angle)?;
                    input.given.insert(prop.into(), args.get(i).cloned().unwrap_or(Value::Null));
                }
                input.given.remove("symmetric");
                input.given.remove("to");
            }
            ("fusion.RevolveFeatureInput", "setOneSideToExtent") => {
                self.target(args, 0, None)?;
                // Fusion takes a direction, and always turns towards the normal of the profile's plane.
                if args.get(1).is_some() {
                    self.vector(args, 1)?;
                }
                input.given.insert("to".into(), args.get(0).cloned().unwrap_or(Value::Null));
                for other in ["angle", "against", "symmetric"] {
                    input.given.remove(other);
                }
            }
            ("fusion.HoleFeatureInput", _) => match name {
                "setPositionBySketchPoint" | "setPositionBySketchPoints" => {
                    let wanted = "points of one sketch in the same component";
                    let mut at: Option<(String, Vec<String>)> = None;
                    for obj in self.objs(args, 0, wanted)? {
                        let Obj::SketchPoint(s, id) = obj else { return Err(args.wrong(0, wanted)) };
                        let (sketch, points) = at.get_or_insert_with(|| (s.clone(), Vec::new()));
                        if *sketch != s || self.component_of(&s) != c {
                            return Err(args.wrong(0, wanted));
                        }
                        if !points.contains(&id) {
                            points.push(id);
                        }
                    }
                    input.points = Some(at.ok_or_else(|| args.wrong(0, wanted))?);
                }
                "setDistanceExtent" => {
                    input.depth = Some(self.quantity(args, 0, Kind::Length)?);
                    input.extent = None;
                }
                "setAllExtent" => {
                    if direction(0)? != Direction::Positive {
                        return Err(needs_fusion("A hole that does not go into the face it starts on"));
                    }
                    input.extent = Some(Extent::All { direction: Direction::Positive });
                }
                "setToSimpleHole" => drop(input.given.remove("threadInfo")),
                "setToTappedHole" => {
                    self.thread_arg(args, 0)?;
                    input.given.insert("threadInfo".into(), args.get(0).cloned().unwrap_or(Value::Null));
                }
                "setLengthAndOffset" => {
                    if !input.given.contains_key("threadInfo") {
                        let message = "The hole has no thread that could have a length.";
                        return Err(Failure::new("MODEL_ERROR", message).hint("Call `setToTappedHole` first."));
                    }
                    for (i, prop) in ["threadLength", "threadOffset"].into_iter().enumerate() {
                        self.quantity(args, i, Kind::Length)?;
                        input.given.insert(prop.into(), args.get(i).cloned().unwrap_or(Value::Null));
                    }
                    input.given.insert("isFullLength".into(), false.into());
                }
                _ => return Ok(false),
            },
            ("fusion.FilletFeatureInput", "addConstantRadiusEdgeSet") => {
                let edges = self.edge_refs(args, 0, &c)?;
                let size = self.quantity(args, 1, Kind::Length)?;
                input.sets.push(EdgeSet { edges, size, second: None, chain: args.flag(2, true) });
            }
            ("fusion.ChamferFeatureInput", "addEqualDistanceChamferEdgeSet") => {
                let edges = self.edge_refs(args, 0, &c)?;
                let size = self.quantity(args, 1, Kind::Length)?;
                input.sets.push(EdgeSet { edges, size, second: None, chain: args.flag(2, true) });
            }
            ("fusion.ChamferFeatureInput", "addTwoDistancesChamferEdgeSet") => {
                let edges = self.edge_refs(args, 0, &c)?;
                let (mut one, mut two) = (self.quantity(args, 1, Kind::Length)?, self.quantity(args, 2, Kind::Length)?);
                if args.flag(3, false) {
                    std::mem::swap(&mut one, &mut two);
                }
                input.sets.push(EdgeSet { edges, size: one, second: Some(two), chain: args.flag(4, true) });
            }
            ("fusion.ChamferFeatureInput", "setToEqualDistance" | "setToTwoDistances") => {
                let edges = input.read("edges", |a| self.edge_refs(a, 0, &c))?;
                let chain = input.given.get("isTangentChain") != Some(&Value::Bool(false));
                let second =
                    if name == "setToEqualDistance" { None } else { Some(self.quantity(args, 1, Kind::Length)?) };
                input.sets = vec![EdgeSet { edges, size: self.quantity(args, 0, Kind::Length)?, second, chain }];
            }
            ("fusion.ChamferFeatureInput", "item") => {
                return Err(needs_fusion("Changing an edge set before the chamfer is made"));
            }
            ("fusion.RectangularPatternFeatureInput", "setDirectionTwo") => {
                self.axis_ref(args, 0, &c)?;
                self.quantity(args, 1, Kind::Scalar)?;
                self.quantity(args, 2, Kind::Length)?;
                let at = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
                input.second = Some((at(0), at(1), at(2)));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Makes the feature an input describes.
    fn build(&mut self, input: &Input) -> Got<What> {
        let c = input.component.clone();
        let has = |prop: &str| input.given.get(prop).is_some_and(|v| *v != Value::Null);
        let flag = |prop: &str, default: bool| match input.given.get(prop) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Num(n)) => *n != 0.0,
            _ => default,
        };
        let quantity = |state: &State, prop: &str, kind: Kind, default: Option<&str>| match default {
            Some(default) if !has(prop) => Ok(plain(default)),
            _ => input.read(prop, |a| state.quantity(a, 0, kind)),
        };
        let bodies = |state: &mut State, prop: &str| {
            if has(prop) { input.read(prop, |a| state.body_ids(a, 0, &c)) } else { Ok(Vec::new()) }
        };
        let repeated = |state: &mut State| {
            let what = input.read("inputEntities", |a| state.repeated(a, 0, &c))?;
            State::made_anew(input, &what).map(|()| what)
        };
        // An empty list is the same as none in Fusion.
        let kept =
            |state: &mut State| bodies(state, "participantBodies").map(|list| Some(list).filter(|l| !l.is_empty()));
        Ok(match input.class {
            "fusion.ExtrudeFeatureInput" => {
                let mut extent = input.extent.clone().ok_or_else(|| input.missing("extent"))?;
                if has("taperAngle") {
                    let turn = input.read("taperAngle", |a| self.turn(a, 0))?;
                    match &mut extent {
                        Extent::Distance { taper, .. } | Extent::Symmetric { taper, .. } | Extent::To { taper, .. } => {
                            *taper = turn;
                        }
                        _ => return Err(needs_fusion("A taper on an extrusion without one set distance")),
                    }
                }
                let Drawn { profiles, faces, open } = input.read("profile", |a| self.areas(a, 0, &c))?;
                if open.is_some() && input.thin.is_none() {
                    return Err(thin_only());
                }
                let mut thin = input.thin.clone();
                if let Some(thin) = &mut thin {
                    if matches!(extent, Extent::All { direction: Direction::Both }) {
                        let side = || Side { end: Far::All {}, taper: plain(ZERO) };
                        extent = Extent::Sides { one: side(), two: side() };
                    }
                    match (&extent, &thin.two) {
                        (Extent::Sides { .. }, None) => {
                            let why = "Of a thin extrusion with two sides each has a wall.";
                            return Err(Failure::new("MODEL_ERROR", why)
                                .hint("Give `setThinExtrude` the location and the thickness twice."));
                        }
                        (Extent::Sides { .. }, Some(_)) => {}
                        // Fusion takes a second wall and makes nothing of it.
                        _ => thin.two = None,
                    }
                }
                let (operation, home) = input.read("operation", |a| self.operation_from(a, 0, &c))?;
                What::Extrude(Extrude {
                    home,
                    profiles,
                    faces,
                    open,
                    thin,
                    operation,
                    start: if has("startExtent") { input.read("startExtent", |a| self.start(a, 0, &c))? } else { None },
                    extent,
                    bodies: kept(self)?,
                    joined: true,
                    forward: true,
                })
            }
            "fusion.RevolveFeatureInput" => {
                let Drawn { profiles, faces, open } = input.read("profile", |a| self.areas(a, 0, &c))?;
                if open.is_some() {
                    return Err(needs_fusion("A revolution of curves that do not close"));
                }
                let (operation, home) = input.read("operation", |a| self.operation_from(a, 0, &c))?;
                What::Revolve(Revolve {
                    home,
                    profiles,
                    faces,
                    axis: input.read("axis", |a| self.revolve_axis(a, 0, &c))?,
                    operation,
                    angle: if has("to") {
                        plain("0.0 deg")
                    } else if has("angle") {
                        input.read("angle", |a| self.turn(a, 0))?
                    } else {
                        return Err(input.missing("angle"));
                    },
                    against: if has("against") { Some(input.read("against", |a| self.turn(a, 0))?) } else { None },
                    to: if has("to") { Some(input.read("to", |a| self.target(a, 0, Some(&c)))?) } else { None },
                    symmetric: flag("symmetric", false),
                    forward: true,
                    bodies: kept(self)?,
                    joined: true,
                })
            }
            "fusion.SweepFeatureInput" => {
                let mut sweep = Sweep {
                    profiles: input.read("profile", |a| self.profile_refs(a, 0, &c))?,
                    path: input.read("path", |a| self.path_refs(a, 0, &c))?,
                    operation: input.read("operation", |a| self.operation(a, 0))?,
                    one: quantity(self, "distanceOne", Kind::Scalar, Some("1"))?,
                    against: false,
                    two: Some(quantity(self, "distanceTwo", Kind::Scalar, Some("1"))?),
                    twist: quantity(self, "twistAngle", Kind::Angle, Some(ZERO))?,
                    taper: quantity(self, "taperAngle", Kind::Angle, Some(ZERO))?,
                    parallel: flag("orientation", false),
                    bodies: kept(self)?,
                    joined: true,
                    forward: true,
                };
                let [along, against] = self.model.sweep_sides(&c, &sweep).map_err(failure)?;
                if !(along && against) {
                    (sweep.two, sweep.against) = (None, against);
                }
                What::Sweep(sweep)
            }
            "fusion.LoftFeatureInput" => What::Loft(Loft {
                sections: input.sections.iter().map(Given::section).collect(),
                operation: input.read("operation", |a| self.operation(a, 0))?,
                closed: flag("isClosed", false),
                bodies: kept(self)?,
            }),
            "fusion.HoleFeatureInput" => {
                let (sketch, points) = input.points.clone().ok_or_else(|| input.missing("position"))?;
                let depth = match (&input.extent, &input.depth) {
                    (Some(_), _) => None,
                    (None, Some(depth)) => Some(depth.clone()),
                    (None, None) => return Err(input.missing("depth")),
                };
                let thread = if has("threadInfo") {
                    let (mut thread, _) = input.read("threadInfo", |a| self.thread_arg(a, 0))?;
                    if has("threadLength") && !flag("isFullLength", false) {
                        thread.reach = Some(Reach {
                            offset: quantity(self, "threadOffset", Kind::Length, None)?,
                            length: quantity(self, "threadLength", Kind::Length, None)?,
                        });
                    } else if !flag("isFullLength", false) {
                        // What Fusion does with one that is not told how long: 10 mm below what is on top.
                        let is = |q: &Quantity, kind: Kind| self.model.evaluate(&q.expression, kind).map_err(failure);
                        let head = match &input.head {
                            None => 0.0,
                            Some(Head::Counterbore { depth, .. }) => is(depth, Kind::Length)?,
                            Some(Head::Countersink { diameter, angle }) => {
                                let inner = is(&quantity(self, "diameter", Kind::Length, None)?, Kind::Length)?;
                                (is(diameter, Kind::Length)? - inner) * 0.5 / (is(angle, Kind::Angle)? * 0.5).tan()
                            }
                        };
                        let length = plain(&self.model.doc.units.show(1.0 + head, Kind::Length));
                        thread.reach = Some(Reach { offset: plain("0 mm"), length });
                    }
                    Some(thread)
                } else {
                    None
                };
                What::Hole(Hole {
                    thread,
                    sketch,
                    points,
                    diameter: quantity(self, "diameter", Kind::Length, None)?,
                    tip: quantity(self, "tipAngle", Kind::Angle, Some("118 deg"))?,
                    depth,
                    head: input.head.clone(),
                    bodies: kept(self)?,
                })
            }
            "fusion.ThreadFeatureInput" => {
                let (mut thread, inside) = input.read("threadInfo", |a| self.thread_arg(a, 0))?;
                if !flag("isFullLength", true) {
                    if !has("threadLength") {
                        return Err(input.missing("threadLength"));
                    }
                    thread.reach = Some(Reach {
                        offset: quantity(self, "threadOffset", Kind::Length, Some("0 mm"))?,
                        length: quantity(self, "threadLength", Kind::Length, None)?,
                    });
                }
                // Fusion goes by the input, whatever the info says.
                thread.left = !flag("isRightHanded", true);
                What::Thread(Threaded {
                    faces: input.read("inputCylindricalFaces", |a| self.round_faces(a, 0, &c))?,
                    thread,
                    inside,
                    end: if flag("threadLocation", false) { End::Low } else { End::High },
                })
            }
            "fusion.FilletFeatureInput" | "fusion.ChamferFeatureInput" => {
                let mut sets = input.sets.clone();
                if sets.is_empty() {
                    return Err(input.missing("edges"));
                }
                if input.class == "fusion.FilletFeatureInput" && !flag("isTangentChain", true) {
                    sets.iter_mut().for_each(|s| s.chain = false);
                }
                if input.class == "fusion.FilletFeatureInput" {
                    What::Fillet(Fillet { sets })
                } else {
                    What::Chamfer(Chamfer { sets })
                }
            }
            "fusion.ShellFeatureInput" => {
                let wanted = "an ObjectCollection of faces to open, or of bodies";
                let (mut faces, mut whole): (Vec<FaceRef>, Vec<String>) = (Vec::new(), Vec::new());
                for obj in input.read("inputEntities", |a| self.objs(a, 0, wanted))? {
                    match obj {
                        Obj::Body(_, id) if self.home(&id) == c => whole.push(id.to_string()),
                        Obj::Face(site, f) if self.home(&site.body) == c => {
                            let (site, f) = self.current_face(&site, f)?;
                            let more = if flag("isTangentChain", true) {
                                crate::brep::smooth_neighbours(&site.brep, f)
                            } else {
                                Vec::new()
                            };
                            for f in std::iter::once(f).chain(more) {
                                let r = self.face_of(&site, f);
                                if !faces.contains(&r) {
                                    faces.push(r);
                                }
                            }
                        }
                        _ => return Err(input.read::<()>("inputEntities", |a| Err(a.wrong(0, wanted))).unwrap_err()),
                    }
                }
                if !has("insideThickness") {
                    return Err(input.missing("insideThickness"));
                }
                What::Shell(Shell {
                    faces,
                    bodies: whole,
                    thickness: quantity(self, "insideThickness", Kind::Length, None)?,
                })
            }
            "fusion.CombineFeatureInput" => What::Combine(Combine {
                target: bodies(self, "targetBody")?.into_iter().next().ok_or_else(|| input.missing("target"))?,
                tools: bodies(self, "toolBodies")?,
                operation: input.read("operation", |a| self.operation(a, 0))?,
                keep: flag("isKeepToolBodies", false),
            }),
            "fusion.MirrorFeatureInput" => What::Mirror(Mirror {
                what: repeated(self)?,
                plane: input.read("mirrorPlane", |a| self.plane_arg(a, 0, &c))?,
                combine: flag("isCombine", false),
            }),
            "fusion.RectangularPatternFeatureInput" => {
                let one = Row {
                    axis: input.read("directionOneEntity", |a| self.row_axis(a, 0, &c))?,
                    count: quantity(self, "quantityOne", Kind::Scalar, None)?,
                    distance: quantity(self, "distanceOne", Kind::Length, None)?,
                    way: Way::Fusion,
                    symmetric: flag("isSymmetricInDirectionOne", false),
                };
                let two = match input.second.clone() {
                    None => None,
                    Some((axis, count, distance)) => {
                        let names = ["directionTwoEntity", "quantityTwo", "distanceTwo"].map(str::to_owned);
                        let what = "RectangularPatternFeatureInput.setDirectionTwo".to_owned();
                        let args = Args { what, names: &names, list: vec![axis, count, distance] };
                        Some(Row {
                            axis: self.row_axis(&args, 0, &c)?,
                            count: self.quantity(&args, 1, Kind::Scalar)?,
                            distance: self.quantity(&args, 2, Kind::Length)?,
                            way: Way::Fusion,
                            symmetric: flag("isSymmetricInDirectionTwo", false),
                        })
                    }
                };
                What::Rectangular(Rectangular {
                    what: repeated(self)?,
                    one,
                    two,
                    whole: !flag("patternDistanceType", false),
                    without: Vec::new(),
                })
            }
            "fusion.CircularPatternFeatureInput" => {
                let axis = input.read("axis", |a| self.axis_ref(a, 0, &c))?;
                What::Circular(Circular {
                    what: repeated(self)?,
                    count: quantity(self, "quantity", Kind::Scalar, Some("3"))?,
                    angle: quantity(self, "totalAngle", Kind::Angle, Some("360 deg"))?,
                    symmetric: flag("isSymmetric", false),
                    forward: matches!(axis, AxisRef::Face(_)),
                    without: Vec::new(),
                    impossible: false,
                    axis,
                })
            }
            "fusion.PathPatternFeatureInput" => {
                if flag("isFlipDirection", false) {
                    return Err(Failure::new("MODEL_ERROR", "Fusion cannot make a pattern along a path flipped."));
                }
                if input.given.get("startPoint").is_some_and(|at| !matches!(at, Value::Num(0.0))) {
                    return Err(needs_fusion("A pattern that begins further along its path").hint(
                        "Fusion lays the copies out wrongly then: draw the path from where the pattern begins.",
                    ));
                }
                let count = quantity(self, "quantity", Kind::Scalar, None)?;
                if self.model.evaluate(&count.expression, Kind::Scalar).map_err(failure)? < 1.5 {
                    let why = "Fusion makes a pattern along a path with two or more.";
                    return Err(Failure::new("MODEL_ERROR", why).hint("Its `quantity` can become 1 afterwards."));
                }
                What::Along(PathPattern {
                    what: repeated(self)?,
                    path: input.read("path", |a| self.path_refs(a, 0, &c))?,
                    count,
                    distance: quantity(self, "distance", Kind::Length, None)?,
                    whole: !flag("patternDistanceType", false),
                    symmetric: flag("isSymmetric", false),
                    turned: flag("isOrientationAlongPath", false),
                })
            }
            _ => return Err(Failure::new("INTERNAL", format!("{} makes nothing.", input.class))),
        })
    }
}
