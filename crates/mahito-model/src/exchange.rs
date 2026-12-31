//! A document as another program can rebuild it, and back.
//!
//! Mahito's documents refer to bodies, profiles, faces and edges by where they came from, names
//! only its own evaluator can follow. An *outline* is the same document with each of those told
//! by where it is and how large, which any program with the same shape can find. `ma push` hands
//! one to Fusion, and `ma pull` gets one back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{Map, Value as Json, json};

use crate::datum::VertexRef;
use crate::doc::{
    AxisRef, Component, Document, EdgeRef, End, Extrude, FaceRef, Feature, Hole, JointEnd, Operation, Parameter,
    PlaneRef, ProfileRef, ROOT, Rectangular, Revolve, Spot, Sweep, Threaded, Through, Way, What,
};
use crate::eval::{
    Body, Course, Model, ModelError, axis_way, borders, edge_ref, face_ref, face_spot, find_edge, find_face,
    find_vertex, made_by, vertex_ref,
};
use crate::material::{Material, STEEL, STEEL_DENSITY};
use crate::place::Axes;
use crate::sketch::{Constraint, Found, Measure, Rule, Shape, Sketch};
use crate::units::{Kind, Units, names};
use mahito_kernel::curves::Drawn;
use mahito_kernel::{EdgeCurve, Frame, Op, Solid, V2, V3, combine, v2};

type Result<T> = std::result::Result<T, ModelError>;

fn bad(what: impl std::fmt::Display) -> ModelError {
    ModelError::new("BAD_OUTLINE", format!("The outline does not read: {what}."))
}

/// Shows every value inside `json` to `change`, which may answer with another to put there.
fn walk(json: &mut Json, change: &mut dyn FnMut(&Json) -> Result<Option<Json>>) -> Result<()> {
    if let Some(other) = change(json)? {
        *json = other;
        return Ok(());
    }
    match json {
        Json::Array(list) => list.iter_mut().try_for_each(|item| walk(item, change)),
        Json::Object(map) => map
            .iter_mut()
            .filter(|(key, _)| !["name", "expression", "comment"].contains(&key.as_str()))
            .try_for_each(|(_, item)| walk(item, change)),
        _ => Ok(()),
    }
}

fn place(body: &Body) -> Json {
    json!({ "component": body.component, "centre": body.brep().centre.array(), "volume": body.brep().volume })
}

/// Which way the axis of a round face points.
fn axis_of<'a>(bodies: impl Iterator<Item = &'a Arc<Body>> + Clone, face: &FaceRef) -> Option<V3> {
    let (body, f) = find_face(bodies, face)?;
    body.brep().surface(f).axis().map(|(_, way)| way)
}

/// What an outline has that Mahito does not, by the feature it is in: threads it has no sizes of, and
/// splines that are drawn otherwise there, and new bodies that end where the design they are in does.
pub fn beyond(outline: &Json) -> Vec<String> {
    let features = outline["timeline"].as_array().into_iter().flatten();
    let named = |f: &Json, why: &dyn std::fmt::Display| format!("{}: {why}", f["name"].as_str().unwrap_or_default());
    let threads = features.clone().filter_map(|f| {
        let is = |key: &str| f["thread"][key].as_str().unwrap_or_default();
        f.get("thread").filter(|t| !t.is_null())?;
        let inside = f["type"] == "hole" || f["inside"] == true;
        let why = crate::thread::measures(is("of"), is("designation"), is("class"), inside).err()?;
        Some(named(f, &why))
    });
    let splines = features.clone().filter(|f| f["type"] == "sketch").filter_map(|f| {
        // Edges that were projected are told by where they are, and shape no spline.
        let plain = |c: &&Json| c.get("projected").is_none();
        let curves: Json = f["curves"].as_array()?.iter().filter(plain).cloned().collect();
        let mut sketch = Sketch::new(PlaneRef::Origin("XY".into()));
        sketch.points = serde_json::from_value(f["points"].clone()).ok()?;
        sketch.curves = serde_json::from_value(curves.clone()).ok()?;
        sketch.constraints = serde_json::from_value(f["constraints"].clone()).ok()?;
        (!as_drawn(&mut sketch, &curves).ok()?).then(|| named(f, &format_args!("a {BENT}")))
    });
    let endless = features.filter(|f| {
        let all = |of: &Json| of.get("all").is_some_and(|all| !all.is_null());
        let extent = &f["extent"];
        let through = all(extent) || ["one", "two"].iter().any(|side| all(&extent["sides"][side]));
        f["type"] == "extrude" && through && (f["operation"] == "new" || f["operation"] == "join")
    });
    let endless = endless.map(|f| named(f, &"a new body or a join that goes through everything"));
    threads.chain(splines).chain(endless).collect()
}

/// What Fusion can do more to a spline than Mahito knows of.
const BENT: &str = "spline that is drawn by more than its points and the tangents at its ends";

/// The note on a body that could not be found just before the feature it ends in.
fn left_out(body: &str, feature: &str, material: &str) -> String {
    format!("{body}: it goes into {feature}, and that it is made of {material} was left out")
}

fn vector(json: &Json) -> Result<V3> {
    serde_json::from_value::<[f64; 3]>(json.clone()).map(V3::from).map_err(|_| bad("a point is three numbers"))
}

/// A feature the document cannot have, as nothing it is made on is there while another, `along`, is suppressed.
struct LeftOut {
    id: String,
    name: String,
    along: String,
    sizes: Vec<String>,
}

impl LeftOut {
    fn new(given: &Json, along: &str) -> LeftOut {
        let mut sizes = Vec::new();
        let _ = walk(&mut given.clone(), &mut |json| {
            let name = json.get("expression").and(json.get("name")).and_then(Json::as_str);
            sizes.extend(name.map(str::to_owned));
            Ok(None)
        });
        let text = |key: &str| given[key].as_str().unwrap_or_default().to_owned();
        LeftOut { id: text("id"), name: text("name"), along: along.to_owned(), sizes }
    }

    /// Whether a part of an outline refers to it or uses one of its sizes.
    fn is_in(&self, json: &Json) -> bool {
        match json {
            Json::String(text) => *text == self.id,
            Json::Array(list) => list.iter().any(|item| self.is_in(item)),
            Json::Object(map) => map.iter().any(|(key, item)| match key.as_str() {
                "expression" => names(item.as_str().unwrap_or_default()).iter().any(|n| self.sizes.contains(n)),
                "name" | "comment" | "along" => false,
                _ => self.is_in(item),
            }),
            _ => false,
        }
    }

    fn needed_by(&self, who: &Json) -> ModelError {
        let LeftOut { name, along, .. } = self;
        let why = format!("It uses {name}, and there is nothing to make that on while {along} is suppressed.");
        let feature = who["name"].as_str().map(str::to_owned);
        ModelError { feature, ..ModelError::new("NEEDS_FUSION", why) }
    }
}

impl Model {
    /// The bodies that are not there as what makes them is suppressed, and what they are made of, if that is
    /// not Fusion's steel. An outline does not tell of them.
    pub fn asleep(&self) -> Vec<(&str, &str)> {
        let doc = &self.doc;
        let suppressed = |id: &str| id.split(':').next().and_then(|f| doc.feature(f)).is_some_and(|f| f.suppressed);
        let own = |material: &str| material != STEEL || doc.density(STEEL) != Some(STEEL_DENSITY);
        let gone = |id: &str| doc.copies.get(id).is_some_and(String::is_empty);
        let away = doc.bodies.iter().filter(|(id, _)| suppressed(id) && !gone(id) && self.body(id).is_none());
        away.map(|(id, name)| (&**name, doc.material_of(id))).filter(|(_, material)| own(material)).collect()
    }

    /// The features that are suppressed, and of which the document's own outline cannot tell where they go: sketches,
    /// and what is made on something that is not there either.
    pub fn adrift<'a>(&self, outline: &'a Json) -> Vec<&'a str> {
        let features = outline["timeline"].as_array().into_iter().flatten();
        let off = features.filter(|f| f["suppressed"] == true);
        let adrift = off.filter(|f| {
            let unseen = f["type"] == "sketch" && f["frame"].is_null();
            unseen || self.loses(f)
        });
        adrift.filter_map(|f| f["name"].as_str()).collect()
    }

    /// Whether a part of the outline names a feature that is suppressed, or a body, face, edge, corner or profile that
    /// is not there. Those that are there are told by where they are.
    fn loses(&self, json: &Json) -> bool {
        match json {
            Json::String(id) => self.doc.bodies.contains_key(id) || self.doc.feature(id).is_some_and(|f| f.suppressed),
            Json::Array(list) => list.iter().any(|item| self.loses(item)),
            Json::Object(map) => {
                let refers =
                    map.contains_key("at") && ["face", "between", "corner"].iter().any(|k| map.contains_key(*k));
                // What a feature is called itself, the bodies it does without, and when a part was pinned.
                let own = ["id", "name", "expression", "comment", "away", "after"];
                (refers && !map.contains_key("body"))
                    || map.get("profiles").and_then(Json::as_array).is_some_and(Vec::is_empty)
                    || map.iter().any(|(key, item)| !own.contains(&key.as_str()) && self.loses(item))
            }
            _ => false,
        }
    }

    /// The first revolve about a round edge, which Mahito took up to 0.1.4 and Fusion does not.
    pub fn about_round_edge(&self) -> Option<&Feature> {
        self.doc.timeline.iter().enumerate().find_map(|(i, f)| {
            let What::Revolve(Revolve { axis: AxisRef::Edge(edge), .. }) = &f.what else { return None };
            let (body, e) = find_edge(self.bodies_after(i).iter(), edge)?;
            (!matches!(body.brep().edges[e].curve, EdgeCurve::Line)).then_some(f)
        })
    }

    /// The document, with everything it refers to told by where it is.
    pub fn outline(&self) -> Json {
        let mut out = serde_json::to_value(&self.doc).unwrap_or_default();
        // They follow from the names, and what a body is made of is told with it.
        for key in ["counters", "made_of", "copies", "numbers"] {
            out.as_object_mut().and_then(|map| map.remove(key));
        }
        for p in out.get_mut("parameters").and_then(Json::as_array_mut).into_iter().flatten() {
            p["value"] = json!(self.value(p["name"].as_str().unwrap_or_default()).map(|(v, _)| v));
        }
        // Fusion moves more of an older chain that is driven, so it has to start elsewhere to come to its place. Where
        // that is in doubt it is the best guess, and `push` says so.
        let (mut shifts, mut doubts) = (BTreeMap::new(), BTreeMap::new());
        for chain in self.driven_there() {
            doubts.extend(chain.doubt.iter().flat_map(|why| chain.parts.iter().map(move |id| (*id, *why))));
            for (id, there) in chain.places.into_iter().flatten() {
                let by = self.place(id).then(&there.inverse());
                if !by.near(&Frame::WORLD, 1e-9) {
                    shifts.insert(id, by);
                }
            }
        }
        for (i, feature) in self.doc.timeline.iter().enumerate() {
            let before = self.bodies_after(i);
            let mut feature = feature.clone();
            let listed = self.listed(&feature.id);
            if let Some(Some(bodies)) = feature.what.participants_mut() {
                *bodies = listed;
            }
            let feature = &feature;
            let mut it = serde_json::to_value(feature).unwrap_or_default();
            let _ = walk(&mut it, &mut |json| {
                if let Some(body) = json.as_str().and_then(|id| before.iter().find(|b| b.id == id)) {
                    return Ok(Some(place(body)));
                }
                let Some(map) = json.as_object() else { return Ok(None) };
                if map.contains_key("expression")
                    && let Some(name) = map.get("name").and_then(Json::as_str)
                {
                    let mut quantity = map.clone();
                    quantity.insert("value".into(), json!(self.value(name).map(|(v, _)| v)));
                    return Ok(Some(Json::Object(quantity)));
                }
                // A point can be on the faces of two bodies that touch, so the body is told as well.
                let on = |body: Option<&Arc<Body>>| {
                    let mut with = map.clone();
                    with.insert("body".into(), place(body?));
                    Some(Json::Object(with))
                };
                if let Ok(face) = serde_json::from_value::<FaceRef>(json.clone()) {
                    return Ok(on(find_face(before.iter(), &face).map(|(b, _)| b)));
                }
                if let Ok(edge) = serde_json::from_value::<EdgeRef>(json.clone()) {
                    let found = find_edge(before.iter(), &edge);
                    let mut with = on(found.map(|(b, _)| b));
                    // The way it runs here. In Fusion it can be the other.
                    if let (Some(with), Some((body, e))) = (&mut with, found) {
                        with["runs"] = json!(body.brep().edges[e].heads().array());
                    }
                    return Ok(with);
                }
                if let Ok(vertex) = serde_json::from_value::<VertexRef>(json.clone()) {
                    return Ok(on(find_vertex(before.iter(), &vertex).map(|(b, _, _)| b)));
                }
                Ok(None)
            });
            // Of the bodies a feature keeps to one can be away, as what made it is suppressed. It is told by its
            // id, for a document that is read from this, and by its name. One that was deleted is left out.
            if feature.what.participants().is_some()
                && let Some(bodies) = it["bodies"].as_array_mut()
            {
                let away = |id: &str| Some(json!({ "away": id, "name": self.doc.bodies.get(id)? }));
                *bodies = bodies.drain(..).filter_map(|b| b.as_str().map_or(Some(b.clone()), away)).collect();
                // Fusion takes no empty list from a script, and would join it to what it touches by now.
                if bodies.iter().all(|b| b.get("away").is_some()) && self.touches(i) {
                    it["alone"] = json!(true);
                }
            }
            if let What::Extrude(Extrude { profiles, .. })
            | What::Revolve(Revolve { profiles, .. })
            | What::Sweep(Sweep { profiles, .. }) = &feature.what
            {
                it["profiles"] = self.told(profiles);
            }
            if let What::Sheet(sheet) = &feature.what
                && !sheet.profiles().is_empty()
            {
                it["profiles"] = self.told(sheet.profiles());
            }
            if let What::Loft(l) = &feature.what {
                for (i, section) in l.sections.iter().enumerate() {
                    if let Through::Profiles(profiles) = &section.through {
                        it["sections"][i]["through"]["profiles"] = self.told(profiles);
                    }
                }
            }
            // Fusion looks for the bodies of a partial revolution on the wrong side of the sketch, and
            // then cuts on the right one. It has to be told which they are.
            if let What::Revolve(r) = &feature.what
                && r.bodies.is_none()
                && matches!(r.operation, Operation::Cut | Operation::Intersect)
            {
                let after = self.bodies_after(i + 1);
                let touched = before.iter().filter(|b| !after.iter().any(|a| Arc::ptr_eq(a, b)));
                it["meets"] = touched.map(|b| place(b)).collect();
            }
            // The axis of a cylinder may point the other way there, and then its ends are called so too.
            if let What::Thread(t) = &feature.what
                && t.thread.reach.is_some()
            {
                it["axes"] =
                    t.faces.iter().filter_map(|r| axis_of(before.iter(), r)).map(|d| json!(d.array())).collect();
            }
            if self.doc.long_sides(&feature.what) == Some(false) {
                it["in_pieces"] = json!(true);
            }
            if let What::Circular(p) = &feature.what
                && let AxisRef::Face(face) = &p.axis
                && !p.forward
                && let Some((body, f)) = find_face(before.iter(), face)
            {
                let ways = axis_way(self, body.brep(), f).zip(axis_of(before.iter(), face));
                it["course"] = json!({ "against": ways.map(|(there, here)| there.dot(here) < 0.0) });
            }
            // An older joint that Fusion puts elsewhere on a face.
            if let What::Joint(j) = &feature.what
                && [&j.one, &j.two].iter().any(|end| self.sits_beside(i, feature, end))
            {
                it["beside"] = json!(true);
            }
            if let What::Datum(_) = feature.what {
                it["makes"] = json!(feature.what.word());
            }
            if let What::Rectangular(p) = &feature.what {
                let courses = self.output(&feature.id).map_or(&[][..], |output| &output.courses);
                for i in 0..p.rows().count() {
                    it[["one", "two"][i]]["course"] = course(p, i, courses.get(i));
                }
            }
            if let What::Occurrence(o) = &feature.what {
                if let Some(by) = shifts.get(feature.id.as_str()) {
                    it["start"] = json!(by.then(&Frame::from_matrix(&o.transform)).matrix());
                }
                if let Some(why) = doubts.get(feature.id.as_str()) {
                    it["doubt"] = json!(why);
                }
            }
            it["name"] = json!(self.doc.feature_name(feature));
            if let (What::Sketch(_), Some(frame)) = (&feature.what, self.output(&feature.id).and_then(|o| o.frame)) {
                it["frame"] = json!(Axes::of(&frame));
            }
            if let What::Sketch(sketch) = &feature.what {
                for (i, entity) in sketch.curves.iter().enumerate() {
                    // One whose face is gone, or has its edge no more, goes on as if it had come by itself.
                    if let (Some(face), Some(edge)) = (&entity.face, &entity.projected)
                        && !entity.stands_in
                        && !borders(before.iter(), face, edge)
                    {
                        it["curves"][i].as_object_mut().and_then(|map| map.remove("face"));
                    }
                    if let (None, Drawn::Spline(curve)) = (&entity.projected, sketch.geometry(entity)) {
                        it["curves"][i]["control"] = curve.points.iter().map(|p| json!([p.x, p.y])).collect();
                    }
                }
            }
            let ends = self.ending(i);
            if !ends.is_empty() {
                it["ends"] = json!(ends);
            }
            out["timeline"][i] = it;
        }
        out["materials"] = json!(self.doc.all_materials());
        out["bodies"] = self.bodies().iter().map(|b| self.made(b)).collect();
        out
    }

    /// Whether a joint is beside the middle that Fusion gives the face it is on: see [`JointEnd::centred`].
    fn sits_beside(&self, i: usize, feature: &Feature, end: &JointEnd) -> bool {
        let Spot::Face(face) = &end.on else { return false };
        let home = end.occurrence.as_ref().map_or(Some(&feature.component), |id| match &self.doc.feature(id)?.what {
            What::Occurrence(o) => Some(&o.places),
            _ => None,
        });
        let own = self.bodies_after(i).iter().filter(|b| Some(&b.component) == home);
        let [here, there] = match find_face(own, face).filter(|_| !end.centred) {
            Some((body, f)) => [false, true].map(|centred| face_spot(body.brep(), f, centred).ok()),
            None => return false,
        };
        here.zip(there).is_none_or(|((here, _), (there, _))| here.dist(there) > 1e-6)
    }

    /// The bodies whose material has to be told just before a feature: those that it joins into another or takes
    /// away whole, which come back as they were when it is suppressed, and those that the features it repeats made,
    /// as a copy can go the same way at once.
    fn ending(&self, i: usize) -> Vec<Json> {
        let doc = &self.doc;
        if doc.materials.is_empty() {
            return Vec::new(); // It is all steel.
        }
        let (before, after) = (self.bodies_after(i), self.bodies_after(i + 1));
        let Feature { what, suppressed, .. } = &doc.timeline[i];
        let copied = |b: &Body| !suppressed && what.repeated().iter().any(|id| made_by(id, &b.id));
        let ends = before.iter().filter(|b| copied(b) || !after.iter().any(|a| a.id == b.id));
        ends.map(|b| self.made(b)).collect()
    }

    /// A body, with its name and what it is made of.
    fn made(&self, b: &Body) -> Json {
        let mut body = place(b);
        body["name"] = json!(self.doc.bodies.get(&b.id));
        body["material"] = json!(self.doc.material_of(&b.id));
        body
    }

    /// Whether a body of its own that a feature made touches one that was there. It counts as if while the feature
    /// is suppressed, as nobody can tell then.
    fn touches(&self, i: usize) -> bool {
        let Feature { id, component, suppressed, .. } = &self.doc.timeline[i];
        let own = self.output(id).map_or(&[][..], |output| &output.bodies);
        let made = || self.bodies_after(i + 1).iter().filter(|b| own.contains(&b.id));
        let one = |a: &Solid, b: &Solid| combine(a, b, Op::Union).map_or(true, |both| both.lumps().len() < 2);
        let mut before = self.bodies_after(i).iter().filter(|b| b.component == *component);
        *suppressed || before.any(|b| made().any(|m| one(&b.solid, &m.solid)))
    }

    /// Profiles by where they are and how large. One that other curves divide by now is several.
    fn told(&self, profiles: &[ProfileRef]) -> Json {
        let mut out: Vec<Json> = Vec::new();
        for (r, (whole, _)) in profiles.iter().zip(self.meant(profiles).unwrap_or_default()) {
            let Some(frame) = self.output(&r.sketch).and_then(|o| o.frame) else { continue };
            // Where the others can't be told apart it is itself, and Fusion says so if it is several there.
            let pieces = self.profiles(&r.sketch).map_or(whole.clone(), |mut all| {
                all.retain(|f| whole.iter().any(|w| w.covers(f)));
                all
            });
            for piece in &pieces {
                let centre = frame.at(piece.centroid()).array();
                let one = json!({ "sketch": r.sketch, "centre": centre, "area": piece.area() });
                if !out.contains(&one) {
                    out.push(one);
                }
            }
        }
        out.into()
    }

    /// Fusion tells the way an extrusion went also where it was given none. That stays only if it would go another
    /// way without, or if that is not known, as of one that is suppressed.
    fn unhint(&mut self, id: &str) {
        let hints = |doc: &mut Document| {
            let Some(What::Extrude(e)) = doc.feature_mut(id).map(|f| &mut f.what) else { return false };
            let untils = e.extent.untils_mut();
            untils.into_iter().filter_map(|until| until.hint.take()).count() > 0
        };
        let mut without = self.clone();
        if !hints(&mut without.doc.clone()) {
            return;
        }
        let edited = without.edit(id, |doc| {
            hints(doc);
            Ok(())
        });
        let ways = |model: &Model| [false, true].map(|second| model.way(id, second));
        let same = |(a, b): (Option<V3>, Option<V3>)| match (a, b) {
            (Some(a), Some(b)) => a.dot(b) > 0.0,
            _ => false,
        };
        if edited.is_ok() && without.issue(id).is_none() && ways(self).into_iter().zip(ways(&without)).all(same) {
            *self = without;
        }
    }

    /// Builds the document an outline describes. Also says what had to be left out of it.
    pub fn from_outline(outline: &Json) -> Result<(Model, Vec<String>)> {
        let read = |key: &str| outline.get(key).cloned().unwrap_or(json!([]));
        let units: Units = serde_json::from_value(read("units")).map_err(bad)?;
        let parameters: Vec<Parameter> = serde_json::from_value(read("parameters")).map_err(bad)?;
        let components: Vec<Component> = serde_json::from_value(read("components")).map_err(bad)?;
        if components.first().is_none_or(|c| c.id != ROOT) {
            return Err(bad("the first component is not the root"));
        }
        let materials: Vec<Material> = serde_json::from_value(read("materials")).map_err(bad)?;
        let rules = serde_json::from_value(read("rules")).map_err(bad)?;
        let empty = Document::new(outline["name"].as_str().unwrap_or("design"), units);
        let mut doc = Document { components, materials, rules, ..empty };
        doc.drop_steel();
        // A parameter may use a dimension of a feature that is still to come, so until everything
        // is there each stands for its value.
        for (p, given) in parameters.iter().zip(read("parameters").as_array().into_iter().flatten()) {
            let value = given["value"].as_f64().ok_or_else(|| bad(format!("{} has no value", p.name)))?;
            let unit = match p.kind.into() {
                Kind::Length => " cm",
                Kind::Angle => " rad",
                Kind::Scalar => "",
            };
            doc.parameters.push(Parameter { expression: format!("{value}{unit}"), ..p.clone() });
        }
        let mut model = Model::new(doc)?;
        let mut notes = Vec::new();
        let mut left: Vec<LeftOut> = Vec::new();
        for given in read("timeline").as_array_mut().into_iter().flatten() {
            let ends = given.as_object_mut().and_then(|map| map.remove("ends"));
            let name = given["name"].as_str().unwrap_or_default().to_owned();
            let named = |e: ModelError| ModelError { feature: e.feature.or_else(|| Some(name.clone())), ..e };
            let copies = given.as_object_mut().and_then(|it| it.remove("copies")).unwrap_or_default();
            let along = given["along"].as_str();
            let settled = match left.iter().find(|gone| gone.is_in(given)) {
                Some(gone) if along.is_none() => return Err(gone.needed_by(given)),
                Some(_) => None,
                None => match model.settle(given.clone(), &mut notes) {
                    Err(e) if along.is_some() && e.code == "LOST_REFERENCE" => None,
                    settled => Some(settled.map_err(named)?),
                },
            };
            let Some(feature) = settled else {
                let gone = LeftOut::new(given, along.unwrap_or_default());
                let there = model.doc.timeline.len();
                model.doc.pin_without(&gone.id, there);
                left.push(gone);
                continue;
            };
            // Now, for the copies this feature makes of them.
            for body in ends.iter().filter_map(Json::as_array).flatten() {
                let (material, told) = (body["material"].as_str().unwrap_or(STEEL), body["name"].as_str());
                match model.body_at(&feature.component, body).map(|found| found.id.clone()) {
                    Ok(id) => model.doc.make_of(&id, material),
                    Err(_) => notes.push(left_out(told.unwrap_or("A body"), &name, material)),
                }
            }
            let id = feature.id.clone();
            model.edit(&id, |doc| {
                doc.timeline.push(feature);
                Ok(())
            })?;
            model.keep_to_rules(&id, &name, &mut notes)?;
            let component = given["component"].as_str().unwrap_or(ROOT);
            if given["suppressed"] == true && !copies.is_null() {
                notes.push(format!("{name}: once it is not suppressed, look where on its closed path it begins"));
            } else if copies.as_array().into_iter().flatten().any(|body| model.body_at(component, body).is_err()) {
                let why =
                    "A pattern that begins elsewhere on a closed path than where that is nearest to what it repeats";
                return Err(named(ModelError::needs_fusion(why)));
            }
            if outline["hinted"] == true {
                model.unhint(&id);
            }
        }
        for p in read("parameters").as_array().into_iter().flatten() {
            if let Some(gone) = left.iter().find(|gone| gone.is_in(p)) {
                return Err(gone.needed_by(p));
            }
        }
        for along in left.iter().map(|gone| &gone.along).collect::<BTreeSet<_>>() {
            let these: Vec<_> = left.iter().filter(|gone| gone.along == *along).map(|gone| &*gone.name).collect();
            let these = these.join(", ");
            notes.push(format!("{these}: left out, as there is nothing to make that on while {along} is suppressed"));
        }
        model.change(0, |doc| {
            doc.parameters = parameters;
            Ok(())
        })?;
        if let Some(issue) = model.first_issue() {
            return Err(issue.clone());
        }
        // A part that was moved, or a chain of joints that was driven before a pin was set, stands elsewhere than where it
        // was put and its joints tell.
        let mut stand = Vec::new();
        for given in read("timeline").as_array().into_iter().flatten().filter(|given| !given["stands"].is_null()) {
            let there = Frame::from_matrix(&serde_json::from_value(given["stands"].clone()).map_err(bad)?);
            let Some(id) = given["id"].as_str().filter(|id| model.doc.feature(id).is_some_and(|f| !f.suppressed))
            else {
                continue;
            };
            if !model.place(id).near(&there, 1e-6) {
                model.keep_at(id, &there)?;
            }
            stand.push((id.to_owned(), given["name"].as_str().unwrap_or_default().to_owned(), there));
        }
        let off = stand.iter().filter(|(id, _, there)| !model.place(id).near(there, 1e-5)).map(|(_, name, _)| &**name);
        let off = off.collect::<Vec<_>>().join(", ");
        if !off.is_empty() {
            notes.push(format!(
                "{off}: not where it is in Fusion, as where it was put, its joints and what is grounded tell otherwise"
            ));
        }
        for body in read("bodies").as_array().into_iter().flatten() {
            let component = body["component"].as_str().unwrap_or(ROOT);
            let Ok(id) = model.body_at(component, body).map(|found| found.id.clone()) else { continue };
            if let Some(material) = body["material"].as_str() {
                model.doc.make_of(&id, material);
            }
            if let Some(name) = body["name"].as_str() {
                model.doc.bodies.insert(id, name.to_owned());
            }
        }
        if let Some(name) = model.doc.unknown_material() {
            return Err(bad(format!("'{name}' is not in its materials")));
        }
        model.doc.number();
        Ok((model, notes))
    }

    /// What a pull has read of an edge counts for a row along it. Only where the rules say the same they go on from
    /// there, so that the row follows a later change as it would in Fusion.
    fn keep_to_rules(&mut self, id: &str, name: &str, notes: &mut Vec<String>) -> Result<()> {
        let Some(What::Rectangular(p)) = self.doc.feature(id).map(|f| &f.what) else { return Ok(()) };
        let courses = self.output(id).map_or(&[][..], |output| &output.courses);
        let mut ways: Vec<Way> = p.rows().map(|row| row.way.clone()).collect();
        // While another direction crosses it, no rule for edges was asked.
        for (way, course) in ways.iter_mut().zip(courses).filter(|(way, c)| matches!(way, Way::Read(_)) && c.runs) {
            let Some((goes, there)) = course.goes.zip(course.there) else { continue };
            if goes.dot(there) > 0.0 {
                *way = Way::Fusion;
            } else {
                notes.push(format!(
                    "{name}: along its edge Fusion goes the other way than Mahito would, and the pattern keeps to that"
                ));
            }
        }
        if p.rows().zip(&ways).all(|(row, way)| row.way == *way) {
            return Ok(());
        }
        self.edit(id, |doc| {
            if let Some(What::Rectangular(p)) = doc.feature_mut(id).map(|f| &mut f.what) {
                p.rows_mut().zip(ways).for_each(|(row, way)| row.way = way);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Reads a feature of an outline, with what it refers to found in the model so far.
    fn settle(&self, mut given: Json, notes: &mut Vec<String>) -> Result<Feature> {
        let component = given["component"].as_str().unwrap_or(ROOT).to_owned();
        let told = given["curves"].clone();
        walk(&mut given, &mut |json| {
            let Some(map) = json.as_object() else { return Ok(None) };
            if let Some(id) = map.get("away") {
                return Ok(Some(id.clone()));
            }
            if map.contains_key("centre") && map.contains_key("volume") {
                return self.body_at(&component, json).map(|body| Some(json!(body.id)));
            }
            if let (Some(body), Some(at)) = (map.get("body"), map.get("at")) {
                let body = self.body_at(&component, body)?;
                let at = at.clone();
                let (told, lost) = if map.contains_key("face") {
                    let r: FaceRef = serde_json::from_value(json!({ "face": "", "at": at })).map_err(bad)?;
                    (
                        find_face([body].into_iter(), &r)
                            .map(|(b, f)| json!(face_ref([].into_iter(), b.brep(), f, &Frame::WORLD))),
                        "face",
                    )
                } else if map.contains_key("corner") {
                    let r: VertexRef = serde_json::from_value(json!({ "corner": [], "at": at })).map_err(bad)?;
                    let found = find_vertex([body].into_iter(), &r);
                    let told = found.and_then(|(b, v, _)| vertex_ref([].into_iter(), b.brep(), v, &Frame::WORLD));
                    (told.map(|r| json!(r)), "corner")
                } else {
                    let r: EdgeRef = serde_json::from_value(json!({ "between": ["", ""], "at": at })).map_err(bad)?;
                    (
                        find_edge([body].into_iter(), &r)
                            .map(|(b, e)| json!(edge_ref([].into_iter(), b.brep(), e, &Frame::WORLD))),
                        "edge",
                    )
                };
                let lost = || ModelError::new("LOST_REFERENCE", format!("There is no {lost} at {at} cm."));
                return told.ok_or_else(lost).map(Some);
            }
            if map.contains_key("centre") && map.contains_key("area") {
                return self.profile_at(map).map(Some);
            }
            Ok(None)
        })?;
        let sheet = given["type"] == "sheet"; // What that makes is its own.
        let mut take = |key: &str| given.as_object_mut().and_then(|map| map.remove(key));
        let (frame, axes, unlisted, way) = (take("frame"), take("axes"), take("unlisted"), take("way"));
        take("along");
        if !sheet {
            take("makes");
        }
        let curves = given["curves"].clone();
        // The way that was read along an edge is a direction there.
        let read = ["one", "two"].map(|row| {
            let way = given.get_mut(row)?.get_mut("way").filter(|way| way["read"][0].is_number())?;
            Some(std::mem::replace(way, json!("fusion"))["read"].take())
        });
        let mut feature: Feature = serde_json::from_value(given).map_err(bad)?;
        if let What::Sketch(sketch) = &mut feature.what {
            // An outline has nothing beside it if its face was whole when it came. Fusion does not say.
            let own = || self.bodies().iter().filter(|b| b.component == component);
            for (c, given) in sketch.curves.iter_mut().zip(told.as_array().into_iter().flatten()) {
                let apart = |key: &str| c.ahead.is_none() || given[key].get("beside").is_some();
                if let Some(face) = c.face.as_mut().filter(|_| apart("face"))
                    && let Some((b, f)) = find_face(own(), face)
                {
                    *face = face_ref(own(), b.brep(), f, &Frame::WORLD);
                }
                if let Some(edge) = c.projected.as_mut().filter(|_| c.face.is_some() && apart("projected"))
                    && let Some((b, e)) = find_edge(own(), edge)
                {
                    *edge = edge_ref(own(), b.brep(), e, &Frame::WORLD);
                }
            }
        }
        if let What::Rectangular(p) = &mut feature.what {
            for (row, read) in p.rows_mut().zip(read) {
                if let (AxisRef::Edge(edge), Some(read)) = (&row.axis, read) {
                    row.way = self.way_along(&component, edge, serde_json::from_value(read).map_err(bad)?)?;
                }
            }
        }
        // About a round face it turns by the rules, where these say what Fusion does.
        if let (What::Circular(p), Some(way)) = (&mut feature.what, way)
            && let AxisRef::Face(face) = &p.axis
            && let Some((body, f)) = find_face(self.bodies().iter(), face)
        {
            let way = vector(&way)?;
            let same = |ours: Option<V3>| ours.is_some_and(|d| d.dot(way) > 0.0);
            p.forward = same(axis_way(self, body.brep(), f)) || !same(axis_of(self.bodies().iter(), face));
        }
        if let What::Occurrence(_) = feature.what {
            feature.name.clear(); // It goes by its component's.
        }
        if let (What::Sketch(sketch), Some(frame)) = (&mut feature.what, frame) {
            if !as_drawn(sketch, &curves)? {
                return Err(ModelError::needs_fusion(&format!("A {BENT}")));
            }
            let theirs: Axes = serde_json::from_value(frame).map_err(bad)?;
            let theirs = theirs.frame();
            let mut ours = self.plane_of(&component, &mut sketch.plane)?;
            if self.doc.holds_axes(&sketch.plane) {
                // It has the axes it has there. Only which way it looks is ours: out of a face, or along the normal
                // of its plane.
                let turned = theirs.z.dot(ours.z) < 0.0;
                sketch.frame = Some(Axes::of(&if turned { Frame { y: -theirs.y, ..theirs } } else { theirs }));
                ours = if turned { Frame::new(theirs.o, ours.z, theirs.x) } else { ours };
                on_plane(&theirs, &ours)?;
                if turned {
                    turn(sketch, &theirs, &ours, &feature.name, notes)?;
                }
            } else {
                turn(sketch, &theirs, &ours, &feature.name, notes)?;
            }
        }
        if let (What::Thread(t), Some(axes)) = (&mut feature.what, axes)
            && t.thread.reach.is_some()
        {
            self.turn_ends(t, &axes, &feature.name, notes)?;
        }
        if unlisted.is_some() {
            notes.push(format!(
                "{}: it is suppressed, and Fusion does not tell now which bodies it keeps to, so in the document it \
                 takes all it meets once it is not",
                feature.name
            ));
        }
        Ok(feature)
    }

    /// Reads the end of a thread that is told with the axes of its faces for the axes they have here.
    fn turn_ends(&self, t: &mut Threaded, axes: &Json, name: &str, notes: &mut Vec<String>) -> Result<()> {
        let mut turned = Vec::new();
        for (r, theirs) in t.faces.iter().zip(axes.as_array().into_iter().flatten()) {
            let ours = axis_of(self.bodies().iter(), r).unwrap_or(V3::ZERO);
            turned.push(ours.dot(vector(theirs)?) < 0.0);
        }
        if turned.first() == Some(&true) {
            t.end = if t.end == End::High { End::Low } else { End::High };
        }
        if turned.windows(2).any(|pair| pair[0] != pair[1]) {
            notes.push(format!("{name}: the thread starts at the other end on some of its faces"));
        }
        Ok(())
    }

    /// The body with this middle and volume.
    fn body_at(&self, component: &str, json: &Json) -> Result<&Arc<Body>> {
        let component = json["component"].as_str().unwrap_or(component);
        let (centre, volume) = (vector(&json["centre"])?, json["volume"].as_f64().unwrap_or(0.0));
        let near = |b: &Arc<Body>| b.brep().centre.dist(centre) + (b.brep().volume - volume).abs().cbrt() * 1e-3;
        self.bodies()
            .iter()
            .filter(|b| b.component == component && (b.brep().volume - volume).abs() < 1e-2 * volume.abs())
            .map(|b| (near(b), b))
            .filter(|(d, b)| *d < 1e-2 * b.brep().bounds.size())
            .min_by(|p, q| p.0.total_cmp(&q.0))
            .map(|(_, b)| b)
            .ok_or_else(|| {
                let at = centre.array().map(|v| format!("{:.3}", v * 10.0)).join(", ");
                ModelError::new(
                    "LOST_REFERENCE",
                    format!("There is no body of {:.3} mm³ around ({at}) mm.", volume * 1e3),
                )
            })
    }

    fn profile_at(&self, map: &Map<String, Json>) -> Result<Json> {
        let sketch = map.get("sketch").and_then(Json::as_str).unwrap_or_default();
        let (centre, area) = (vector(&map["centre"])?, map["area"].as_f64().unwrap_or(0.0));
        let lost = |what: &str| ModelError::new("LOST_REFERENCE", format!("{what} is not in the sketch '{sketch}'."));
        let frame = self.output(sketch).and_then(|o| o.frame).ok_or_else(|| lost("The profile's plane"))?;
        let near = |f: &Found| frame.at(f.centroid()).dist(centre) + (f.area() - area).abs().sqrt() * 1e-3;
        self.profiles(sketch)?
            .iter()
            .filter(|f| (f.area() - area).abs() < 1e-3 * area && near(f) < 1e-2 * area.sqrt())
            .min_by(|p, q| near(p).total_cmp(&near(q)))
            .map(|f| json!(f.refer(sketch)))
            .ok_or_else(|| lost(&format!("A profile of {:.3} mm²", area * 100.0)))
    }
}

/// Reads how hard the splines of a sketch are pulled at from the control points they are told with.
/// Answers whether they are drawn the same here.
fn as_drawn(sketch: &mut Sketch, told: &Json) -> Result<bool> {
    for given in told.as_array().into_iter().flatten() {
        let (Some(id), Some(control)) = (given["id"].as_str(), given.get("control")) else { continue };
        let control: Vec<[f64; 2]> = serde_json::from_value(control.clone()).map_err(bad)?;
        let control: Vec<V2> = control.into_iter().map(|[x, y]| v2(x, y)).collect();
        sketch.read_pulls(id, &control);
        let ours = sketch.curve(id).map(|c| sketch.geometry(c));
        // Fusion's points come to some 1e-8. What else can bend a spline moves them by 1e-3 and more.
        let same = matches!(&ours, Some(Drawn::Spline(curve)) if curve.points.len() == control.len()
            && curve.points.iter().zip(&control).all(|(p, q)| v2(p.x, p.y).dist(*q) < 1e-6));
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether two frames lie in one plane.
fn on_plane(from: &Frame, to: &Frame) -> Result<()> {
    if to.local(from.o).z.abs() > 1e-5 || from.z.dot(to.z).abs() < 1.0 - 1e-9 {
        return Err(ModelError::new("LOST_REFERENCE", "The sketch is not on the plane it says it is on."));
    }
    Ok(())
}

/// Reads a sketch drawn in one frame in another of the same plane. Programs lay a sketch's axes
/// out differently, so level may become upright.
fn turn(sketch: &mut Sketch, from: &Frame, to: &Frame, name: &str, notes: &mut Vec<String>) -> Result<()> {
    on_plane(from, to)?;
    // The way out of a frame and back into it can cost a number its last digit.
    if Axes::of(from) == Axes::of(to) {
        return Ok(());
    }
    let map = |p: [f64; 2]| {
        let q = to.flat(from.at(v2(p[0], p[1])));
        [q.x + 0.0, q.y + 0.0] // not -0
    };
    for point in sketch.points.iter_mut().filter(|p| p.id != "p0") {
        point.at = map(point.at);
    }
    for d in &mut sketch.dimensions {
        d.text = map(d.text);
    }
    let flipped = from.z.dot(to.z) < 0.0;
    let zero = map([0.0; 2]);
    for curve in &mut sketch.curves {
        match &mut curve.shape {
            Shape::Arc { start, end, .. } if flipped => std::mem::swap(start, end),
            Shape::Ellipse { major, minor, .. } | Shape::EllipseArc { major, minor, .. } => {
                let to = map(*major);
                *major = [to[0] - zero[0], to[1] - zero[1]];
                if flipped {
                    *minor = -*minor;
                }
            }
            _ => {}
        }
    }
    let (level, upright) = (to.x.dot(from.x).abs() > 1.0 - 1e-9, to.y.dot(from.x).abs() > 1.0 - 1e-9);
    let swap = |rule: Rule| match rule {
        Rule::Horizontal => Rule::Vertical,
        Rule::Vertical => Rule::Horizontal,
        Rule::LevelPoints => Rule::PlumbPoints,
        Rule::PlumbPoints => Rule::LevelPoints,
        other => other,
    };
    if upright {
        sketch.constraints.iter_mut().for_each(|c| c.rule = swap(c.rule));
        for d in &mut sketch.dimensions {
            d.measure = match d.measure {
                Measure::DistanceX => Measure::DistanceY,
                Measure::DistanceY => Measure::DistanceX,
                other => other,
            };
        }
    } else if !level {
        let kept = sketch.constraints.len() + sketch.dimensions.len();
        sketch.constraints.retain(|c: &Constraint| swap(c.rule) == c.rule);
        sketch.dimensions.retain(|d| !matches!(d.measure, Measure::DistanceX | Measure::DistanceY));
        let gone = kept - sketch.constraints.len() - sketch.dimensions.len();
        if gone > 0 {
            notes.push(format!(
                "{name}: {gone} horizontal or vertical constraints and dimensions were left out, because the axes \
                 of the sketch here slant to those it has in Fusion."
            ));
        }
    }
    Ok(())
}

impl Document {
    /// Sets the counters names are numbered by to what the names in use have reached.
    fn number(&mut self) {
        let mut seen: Vec<(String, u32)> = Vec::new();
        let tail = |name: &str| -> Option<(String, u32)> {
            let word = name.trim_end_matches(|c: char| c.is_ascii_digit());
            Some((word.trim_end().to_owned(), name[word.len()..].parse().ok()?))
        };
        let mut reached = 0;
        // In a component that a feature made the names count for themselves, but for those of sketches.
        let made: Vec<&str> =
            self.timeline.iter().filter(|f| f.what.home().is_some()).map(|f| f.component.as_str()).collect();
        for f in &self.timeline {
            seen.extend(tail(&f.id).map(|(_, n)| ("feature".into(), n)));
            let joint = matches!(f.what, What::Joint(_));
            let apart = !joint && !matches!(f.what, What::Sketch(_)) && made.contains(&f.component.as_str());
            // An older document has joints that are called by a motion they no longer have.
            let own = |word: &str| word == f.what.called() || joint && ["Rigid", "Revolute", "Slider"].contains(&word);
            let counter = f.what.counter(&f.component);
            // Axes and points are counted in every component on its own.
            let counted = !apart || counter != f.what.word();
            if let Some((_, n)) = tail(&f.name).filter(|(word, _)| own(word) && counted) {
                seen.push((counter, n));
            }
            if let What::Sheet(_) = f.what {
                // The first of them used up a number along with its rule.
                seen.push(("d".into(), 1));
            }
            if let What::Hole(Hole { thread: Some(thread), .. }) = &f.what {
                seen.push(("Thread".into(), thread.number));
            }
            let mut own = None;
            f.what.each(&mut |_, _, q| own = own.max(tail(&q.name).filter(|(word, _)| word == "d").map(|(_, n)| n)));
            // A mirror shows none of its numbers, so they come after those of the features before it.
            reached = reached.max(own.unwrap_or(reached) + f.what.unseen());
        }
        seen.extend((reached > 0).then(|| ("d".into(), reached)));
        seen.extend(self.components.iter().filter_map(|c| tail(&c.name)).filter(|(word, _)| word == "Component"));
        seen.extend(self.rules.iter().filter_map(|rule| tail(&rule.id)).map(|(_, n)| ("rule".into(), n)));
        seen.extend(self.names_in_use().iter().filter_map(|n| tail(n)).filter(|(word, _)| word == "d"));
        for (id, name) in &self.bodies {
            let owner = id.split(':').next().and_then(|f| self.feature(f));
            if let (Some(f), Some((word, n))) = (owner, tail(name))
                && word == "Body"
            {
                seen.push((format!("body:{}", f.component), n));
            }
        }
        for (word, n) in seen {
            let counter = self.counters.entry(word).or_default();
            *counter = n.max(*counter);
        }
    }
}

impl Model {
    /// The plane a reference means at the end of the timeline, as a sketch would lie in it.
    fn plane_of(&self, component: &str, plane: &mut PlaneRef) -> Result<Frame> {
        self.clone().work(component).plane(plane)
    }
}

/// The way a row of a pattern goes, whether that is against the way it goes in Fusion, which nobody may know, and
/// whether an edge says it there itself. Of one that could not be looked at there is only that.
fn course(p: &Rectangular, i: usize, course: Option<&Course>) -> Json {
    let row = p.rows().nth(i).unwrap_or(&p.one);
    match course {
        Some(Course { goes: Some(goes), there, runs, .. }) => {
            let there = if row.way == Way::Drawn { *there } else { Some(*goes) };
            json!({ "goes": goes.array(), "against": there.map(|d| goes.dot(d) < 0.0), "runs": runs })
        }
        _ => {
            let turns =
                matches!(row.axis, AxisRef::Edge(_)) || (p.two.is_some() && matches!(row.axis, AxisRef::Line(_)));
            json!({ "unseen": row.way == Way::Drawn && turns })
        }
    }
}
