//! What happened to a document between two of its steps: to its shapes, and to what they are made from.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mahito_headless::Placed;
use mahito_kernel::{Bounds, Brep, Op, Solid, combine};
use mahito_model::doc::{Feature, Parameter, What};
use mahito_model::material::STEEL;
use mahito_model::sheet::Rule;
use mahito_model::sketch::{Shape, Sketch};
use mahito_model::units::{names, renamed};
use mahito_model::{Definition, Document, Model};
use serde_json::{Map, Value as Json, json};

use crate::compare::{alone, near_density, same_body, same_material};

/// A document at one of its steps.
pub struct Side {
    /// Which step it is, for the answer.
    pub told: Json,
    /// None if the file does not read.
    pub doc: Option<Document>,
    /// Or why it does not work out.
    pub shapes: Result<Shapes, String>,
}

pub struct Shapes {
    pub model: Model,
    pub bodies: Vec<Body>,
    pub issues: Json,
}

pub struct Body {
    placed: Placed,
    /// As `measure` has it, with each face.
    measured: Json,
}

impl Body {
    /// Both lists have the bodies in one order.
    pub fn all(placed: Vec<Placed>, measured: Json) -> Vec<Body> {
        let measured = measured.as_array().cloned().unwrap_or_default();
        placed.into_iter().zip(measured).map(|(placed, measured)| Body { placed, measured }).collect()
    }

    /// Its name, after the occurrences it is in.
    fn name(&self) -> &str {
        self.measured["body"].as_str().unwrap_or_default()
    }

    fn told(&self) -> Json {
        let of = &self.measured;
        let ends = [&of["min"], &of["max"]].map(|end| serde_json::from_value::<[f64; 3]>(end.clone()).ok());
        let extent = if let [Some(min), Some(max)] = ends { extent(min, max) } else { Json::Null };
        let (volume, area) = (of["volume"].as_f64().map(round), of["area"].as_f64().map(round));
        json!({ "volume_cm3": volume, "area_cm2": area, "bounding_box": extent, "faces": of["faces"] })
    }
}

/// What a picture of the difference shows.
#[derive(Default)]
pub struct Change {
    pub added: Vec<Arc<Brep>>,
    pub removed: Vec<Arc<Brep>>,
}

fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6 + 0.0 // not -0
}

fn extent(min: [f64; 3], max: [f64; 3]) -> Json {
    let size: [f64; 3] = std::array::from_fn(|i| ((max[i] - min[i]) * 1e5).round() / 1e4);
    json!({ "min": min.map(round), "max": max.map(round), "size_mm": size })
}

/// Whether two stand for the same thing.
type Told<'a, T> = &'a dyn Fn(&T, &T) -> bool;

/// What stands for the same thing in two lists, by their places there. What is on one side only comes
/// alone. `by` has the ways to tell, the surest first.
fn pairs<T>(before: &[T], after: &[T], by: &[Told<T>]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut partner: Vec<Option<usize>> = vec![None; after.len()];
    let mut left: Vec<usize> = (0..before.len()).collect();
    for same in by {
        left.retain(|&i| {
            let found = (0..after.len()).find(|&j| partner[j].is_none() && same(&before[i], &after[j]));
            found.inspect(|&j| partner[j] = Some(i)).is_none()
        });
    }
    let kept = partner.into_iter().enumerate().map(|(j, i)| (i, Some(j)));
    kept.chain(left.into_iter().map(|i| (Some(i), None))).collect()
}

/// The answer, without the lists that have nothing in them.
#[derive(Default)]
struct Lists {
    same: usize,
    lists: Map<String, Json>,
}

impl Lists {
    fn add(&mut self, list: &str, item: Json) {
        if let Some(list) = self.lists.entry(list).or_insert(json!([])).as_array_mut() {
            list.push(item);
        }
    }

    fn count(&self, list: &str) -> usize {
        self.lists.get(list).and_then(Json::as_array).map_or(0, Vec::len)
    }

    /// Adds what is wrong to an item, which may have something wrong with it already.
    fn problem(&mut self, (list, at): (&str, usize), why: &str) {
        let problem = &mut self.lists[list][at]["problem"];
        *problem = json!(problem.as_str().map_or(why.to_owned(), |other| format!("{other} {why}")));
    }

    /// The same for what has no more to it than a name and a text.
    fn set(&mut self, list: &str, name: &str, text: impl Into<Json>) {
        self.lists.entry(list).or_insert(json!({}))[name] = text.into();
    }

    fn told(self) -> Json {
        let mut out = json!({ "same": self.same });
        self.lists.into_iter().for_each(|(name, list)| out[name] = list);
        out
    }
}

/// `pulled`: the document was read from Fusion in between, which numbers everything in it anew.
/// `pictured`: there is to be a picture, which takes some more work.
pub fn compare(before: &Side, after: &Side, pulled: bool, pictured: bool) -> (Json, Option<Change>) {
    let mut out = json!({ "document": null, "before": before.told, "after": after.told });
    let mut change = None;
    match (&before.shapes, &after.shapes) {
        (Ok(was), Ok(now)) => {
            let (told, same, found) = bodies(was, now, pulled, pictured);
            (out["same"], out["bodies"], change) = (json!(same), told, found);
        }
        _ => {
            out["bodies"] = json!({ "problem": "Not compared, because one of the two steps could not be worked out." })
        }
    }
    if let (Some(was), Some(now)) = (&before.doc, &after.doc) {
        let values = [before, after].map(|side| side.shapes.as_ref().ok().map(|shapes| &shapes.model));
        contents(&mut out, was, now, values, pulled);
    }
    if pulled {
        out["note"] = json!(
            "The document was read from Fusion in between, which numbers everything in it anew. Features are told \
             apart by their names there, and only their dimensions are compared."
        );
    }
    if let Ok(shapes) = &before.shapes
        && shapes.issues != json!([])
    {
        out["before"]["issues"] = shapes.issues.clone();
    }
    out["issues"] = after.shapes.as_ref().map_or(json!([]), |shapes| shapes.issues.clone());
    (out, change)
}

// --- the shapes ----------------------------------------------------------------------------------

/// What a body has gained or lost.
#[derive(Clone)]
struct Part {
    /// As the modeller left it: a boolean needs its facets flat, and those of a `Brep` are not.
    solid: Arc<Solid>,
    brep: Arc<Brep>,
}

impl Part {
    /// None if there is nothing to it.
    fn of(solid: Arc<Solid>) -> Option<Part> {
        let brep = Arc::new(Brep::of(&solid));
        (brep.volume > NOTHING || solid.open.is_some()).then_some(Part { solid, brep })
    }
}

/// A part to paint, and where it is from.
struct Painted {
    part: Part,
    /// Tells its body from others.
    pair: usize,
    /// Where the answer has that body.
    told: (&'static str, usize),
}

/// Less than this, in cm³, is what is left of a face that was there on both sides.
const NOTHING: f64 = 1e-9;

fn bodies(before: &Shapes, after: &Shapes, pulled: bool, pictured: bool) -> (Json, bool, Option<Change>) {
    let by_id = |a: &Body, b: &Body| !pulled && a.placed.id == b.placed.id && a.placed.path == b.placed.path;
    let by_name = |a: &Body, b: &Body| a.name() == b.name();
    let by_shape = |a: &Body, b: &Body| same_body(&a.measured, &b.measured);
    let (mut lists, mut same) = (Lists::default(), true);
    let (mut added, mut removed) = (Vec::new(), Vec::new());
    let mut unknown = Vec::new();
    let found = pairs(&before.bodies, &after.bodies, &[&by_id, &by_name, &by_shape]);
    let found: Vec<_> =
        found.into_iter().map(|(i, j)| (i.map(|i| &before.bodies[i]), j.map(|j| &after.bodies[j]))).collect();
    for (pair, &(was, now)) in found.iter().enumerate() {
        match (was, now) {
            (Some(was), Some(now)) => {
                // The occurrences it is in have names of their own, which are among the features.
                let name = |shapes: &Shapes, body: &Body| shapes.model.doc.bodies.get(&body.placed.id).cloned();
                let named = name(before, was) != name(after, now);
                let (shape, material) =
                    (same_body(&was.measured, &now.measured), same_material(&was.measured, &now.measured));
                if shape && material {
                    if named {
                        lists.add("renamed", json!({ "from": was.name(), "to": now.name() }));
                    } else {
                        lists.same += 1;
                    }
                    continue;
                }
                same = false;
                let mut told = json!({ "body": now.name(), "before": was.told(), "after": now.told() });
                if named {
                    told["was"] = json!(was.name());
                }
                if !material {
                    for (side, body) in [("before", was), ("after", now)] {
                        told[side]["material"] = body.measured["material"].clone();
                        told[side]["mass_kg"] = json!(body.measured["mass"].as_f64().map(|m| round(m * 1e3) / 1e3));
                    }
                }
                if shape {
                    lists.add("changed", told);
                    continue;
                }
                match difference(was, now) {
                    Ok(parts) => {
                        let [gained, lost] = parts;
                        let at = ("changed", lists.count("changed"));
                        for (key, part, list) in [("added", gained, &mut added), ("removed", lost, &mut removed)] {
                            told[key] = part.as_ref().map_or(json!({ "volume_cm3": 0 }), |Part { brep, .. }| {
                                let Bounds { min, max } = brep.bounds;
                                let extent = extent(min.array(), max.array());
                                json!({ "volume_cm3": round(brep.volume), "bounding_box": extent })
                            });
                            list.extend(part.map(|part| Painted { part, pair, told: at }));
                        }
                    }
                    Err(why) => {
                        unknown.push((pair, [was, now]));
                        told["problem"] = json!(format!(
                            "What was added to it and removed could not be worked out, and is not in a picture. {why}"
                        ));
                        // So this is all there is to say where it differs.
                        for (key, faces) in
                            ["only_before", "only_after"].into_iter().zip(alone(&was.measured, &now.measured))
                        {
                            told[key] = json!(faces);
                        }
                    }
                }
                lists.add("changed", told);
            }
            (was, now) => {
                same = false;
                let (list, body, other) = match (was, now) {
                    (Some(body), _) => ("removed", body, after),
                    (_, Some(body)) => ("added", body, before),
                    _ => continue,
                };
                let mut told = body.told();
                told["body"] = json!(body.name());
                if let Some(why) = missing(body, &other.model) {
                    told["because"] = json!(why);
                }
                let at = (list, lists.count(list));
                lists.add(list, told);
                let whole = Part::of(body.placed.solid.clone()).map(|part| Painted { part, pair, told: at });
                if was.is_some() { &mut removed } else { &mut added }.extend(whole);
            }
        }
    }
    let change = pictured.then(|| {
        let mut change = Change::default();
        for (these, others, now, side, out) in [
            (&added, &removed, None, 0, &mut change.added),
            (&removed, &added, Some(&found), 1, &mut change.removed),
        ] {
            let unknown: Vec<_> = unknown.iter().map(|(pair, sides)| (*pair, sides[side])).collect();
            for this in these {
                let now = |pair: usize| now.and_then(|found| found[pair].1);
                match beyond(this, others, now, &unknown) {
                    Ok(left) => out.extend(left),
                    Err(why) => lists.problem(
                        this.told,
                        &format!("What of it went from one body to another could not be worked out, so it has no colour in the picture. {why}"),
                    ),
                }
            }
        }
        change
    });
    (lists.told(), same, change)
}

/// Why a body is not in a model, if a feature it comes from is there but could not be worked out.
fn missing(body: &Body, model: &Model) -> Option<String> {
    let maker = body.placed.id.split(':').next().unwrap_or_default();
    let from = body.placed.path.iter().map(String::as_str).chain([maker]);
    from.into_iter().find_map(|id| model.issue(id)).map(ToString::to_string)
}

/// What a body has gained and what it has lost.
fn difference(before: &Body, after: &Body) -> Result<[Option<Part>; 2], String> {
    let less = |a: &Solid, b: &Solid| {
        let left = combine(a, b, Op::Difference).map_err(|e| e.to_string())?;
        // Where the two were cut into other facets, slivers are left between them.
        let lumps = left.lumps().into_iter().filter(|lump| Brep::of(lump).volume > NOTHING);
        let left = lumps.reduce(|all, lump| all.beside(&lump));
        Ok::<_, String>(left.and_then(|solid| Part::of(Arc::new(solid))))
    };
    let (was, now) = (&before.placed.solid, &after.placed.solid);
    if was.open.is_some() || now.open.is_some() {
        return Err("That takes two solids, and this is a surface.".into());
    }
    let parts = [less(now, was)?, less(was, now)?];
    let volume = |part: &Option<Part>| part.as_ref().map_or(0.0, |part| part.brep.volume);
    let whole = |body: &Body| body.measured["volume"].as_f64().unwrap_or(f64::NAN);
    let off = (volume(&parts[0]) - volume(&parts[1])) - (whole(after) - whole(before));
    if off.abs() <= 1e-6 * whole(after).max(whole(before)).max(1.0) {
        Ok(parts)
    } else {
        Err(format!("The two do not add up: they are {:.6} cm³ off.", off.abs()))
    }
}

/// What is left of a part without what went from one body to another: what this one gained and one of
/// the others lost, or the other way round. Where a body only came to lie in another, nothing did.
///
/// `now` has the other bodies in the later step, for a part that is gone. If one of them got some of it,
/// as when two are combined, it has what the two shared as well.
///
/// `unknown` has the bodies whose own change could not be worked out, as they are on the other side.
/// Nobody can say of what lies in one of those whether it is from there.
fn beyond<'a>(
    this: &Painted,
    others: &[Painted],
    now: impl Fn(usize) -> Option<&'a Body>,
    unknown: &[(usize, &Body)],
) -> Result<Option<Arc<Brep>>, String> {
    let mut left = this.part.clone();
    // Nothing of a surface goes into another body.
    if left.solid.open.is_some() {
        return Ok(Some(left.brep));
    }
    let less = |from: &Part, solid: &Solid| {
        combine(&from.solid, solid, Op::Difference).map(|solid| Part::of(Arc::new(solid))).map_err(|e| e.to_string())
    };
    for other in others.iter().filter(|other| other.pair != this.pair && other.part.solid.open.is_none()) {
        if !left.brep.bounds.touches(&other.part.brep.bounds, 0.0) {
            continue;
        }
        let Some(mut rest) = less(&left, &other.part.solid)? else { return Ok(None) };
        if left.brep.volume - rest.brep.volume > 1e-6 * left.brep.volume
            && let Some(body) = now(other.pair)
        {
            rest = match less(&left, &body.placed.solid)? {
                Some(rest) => rest,
                None => return Ok(None),
            };
        }
        left = rest;
    }
    for (_, body) in unknown.iter().filter(|(pair, _)| *pair != this.pair) {
        let solid = &body.placed.solid;
        if solid.open.is_none() && left.brep.bounds.touches(&solid.bounds(), 0.0) {
            let rest = less(&left, solid)?.map_or(0.0, |rest| rest.brep.volume);
            if left.brep.volume - rest > 1e-6 * left.brep.volume {
                return Err(format!(
                    "Some of it is in the same place as {0}, and what {0} gained and lost is not known.",
                    body.name()
                ));
            }
        }
    }
    Ok(Some(left.brep))
}

// --- what they are made from ---------------------------------------------------------------------

/// What names of parameters became, one after another.
#[derive(Default)]
struct Renames(Vec<(String, String)>);

impl Renames {
    fn apply(&self, text: &str) -> String {
        self.0.iter().fold(text.to_owned(), |text, (from, to)| renamed(&text, from, to))
    }
}

fn find<'a>(doc: &'a Document, name: &str) -> Option<&'a Parameter> {
    doc.parameters.iter().find(|p| p.name == name)
}

/// Adds what differs in the parameters, features and sketches of two documents.
fn contents(out: &mut Json, before: &Document, after: &Document, models: [Option<&Model>; 2], pulled: bool) {
    for (key, was, now) in [("units", before.units.symbol(), after.units.symbol()), ("name", &before.name, &after.name)]
    {
        if was != now {
            out[key] = json!(format!("{was} -> {now}"));
        }
    }
    let kind = |f: &Feature| if matches!(f.what, What::Joint(_)) { "Joint" } else { f.what.word() };
    let by_id = |a: &Feature, b: &Feature| !pulled && a.id == b.id && kind(a) == kind(b);
    let by_name = |a: &Feature, b: &Feature| {
        kind(a) == kind(b) && a.component == b.component && before.feature_name(a) == after.feature_name(b)
    };
    let found = pairs(&before.timeline, &after.timeline, &[&by_id, &by_name]);
    // In the later model, a reference of before finds what became of the thing it meant.
    let both = |(i, j): (Option<usize>, Option<usize>)| {
        let (was, now) = (i.map(|i| &before.timeline[i]), j.map(|j| &after.timeline[j]));
        let seen: Vec<_> = [models[1].zip(j), models[0].zip(i)].into_iter().flatten().collect();
        (was, now, was.zip(now).map(|(was, now)| Definition::both([was, now], &seen)))
    };
    let found: Vec<_> = found.into_iter().map(both).collect();

    // A dimension with another name in the same place, and a parameter with another in its place.
    let [known, known_now] = [before, after].map(|doc| doc.names_in_use().into_iter().collect::<BTreeSet<_>>());
    let (gone, new) = (|name: &String| !known_now.contains(name), |name: &String| !known.contains(name));
    let mut renames = Renames::default();
    // The expressions of one thing on both sides, which show what a parameter in them is called now.
    let both = |p: &Parameter| Some((p.expression.clone(), find(after, &p.name)?.expression.clone()));
    let mut expressions: Vec<(String, String)> = before.parameters.iter().filter_map(both).collect();
    for [was, now] in found.iter().filter_map(|(_, _, definitions)| definitions.as_ref()) {
        let alike = was.rest == now.rest && was.quantities.len() == now.quantities.len();
        for (i, (_, p, old)) in was.quantities.iter().enumerate() {
            let in_place = now.quantities.get(i).filter(|_| alike);
            let Some((_, q, current)) = in_place.or_else(|| now.quantities.iter().find(|(_, q, _)| q == p)) else {
                continue;
            };
            if gone(p) && new(q) {
                renames.0.push((p.clone(), q.clone()));
            }
            expressions.push((old.clone(), current.clone()));
        }
    }
    // One whose place another has taken in an expression, with nothing else in it changed. Only that
    // links the two: any number of them can be 10 mm. A parameter found so has an expression too.
    let mut next = 0;
    while let Some((old, current)) = expressions.get(next).cloned() {
        next += 1;
        let old = renames.apply(&old);
        let kind = |doc, name: &String| find(doc, name).map(|p: &Parameter| p.kind);
        let mut swaps = Renames(names(&old).into_iter().zip(names(&current)).filter(|(p, q)| p != q).collect());
        if swaps.0.is_empty() || swaps.apply(&old) != current {
            continue;
        }
        swaps.0.retain(|(p, q)| {
            let free = !renames.0.iter().any(|(_, to)| to == q);
            free && gone(p) && new(q) && kind(before, p).is_some() && kind(before, p) == kind(after, q)
        });
        if swaps.0.is_empty() {
            continue;
        }
        let expression = |doc, name: &String| find(doc, name).map(|p: &Parameter| p.expression.clone());
        expressions.extend(swaps.0.iter().filter_map(|(p, q)| expression(before, p).zip(expression(after, q))));
        renames.0.append(&mut swaps.0);
        next = 0; // what did not match before may now
    }
    let mut parameters = Lists::default();
    for p in before.parameters.iter().filter(|p| gone(&p.name)) {
        if !renames.0.iter().any(|(from, _)| *from == p.name) {
            parameters.set("removed", &p.name, p.expression.clone());
        }
    }
    for (from, to) in &renames.0 {
        parameters.add("renamed", json!({ "from": from, "to": to }));
    }
    let was: Vec<_> = before.parameters.iter().map(|p| (renames.apply(&p.name), p)).collect();
    for q in &after.parameters {
        match was.iter().find(|(name, _)| *name == q.name) {
            None => parameters.set("added", &q.name, q.expression.clone()),
            Some((_, p)) if renames.apply(&p.expression) != q.expression => {
                parameters.set("changed", &q.name, format!("{} -> {}", p.expression, q.expression));
            }
            Some((_, p)) if (p.kind, &p.comment) != (q.kind, &q.comment) => {
                let of = |p: &Parameter| format!("{} ({:?}, '{}')", p.expression, p.kind, p.comment);
                parameters.set("changed", &q.name, format!("{} -> {}", of(p), of(q)));
            }
            Some((name, p)) if *name == p.name => parameters.same += 1,
            Some(_) => {}
        }
    }

    let (mut features, mut sketches) = (Lists::default(), Lists::default());
    for (was, now, definitions) in found {
        let Some(one) = now.or(was) else { continue };
        let is_sketch = matches!(one.what, What::Sketch(_));
        let lists = if is_sketch { &mut sketches } else { &mut features };
        let mut told = json!({ "name": if now.is_some() { after } else { before }.feature_name(one) });
        if !is_sketch {
            told["type"] = json!(one.what.word());
        }
        let (Some(was), Some(now), Some(definitions)) = (was, now, definitions) else {
            lists.add(if now.is_some() { "added" } else { "removed" }, told);
            continue;
        };
        let name = before.feature_name(was);
        let mut differs = changes(was, now, &definitions, &renames, models, pulled);
        if !pulled && pinned_otherwise(was, before, after) {
            let changed = differs.entry("changed").or_insert(json!([]));
            changed.as_array_mut().into_iter().for_each(|list| list.push(json!("pins")));
        }
        match (differs.is_empty(), told["name"] == name.as_str()) {
            (true, true) => lists.same += 1,
            (true, false) => lists.add("renamed", json!({ "from": name, "to": told["name"] })),
            (false, kept) => {
                if !kept {
                    told["was"] = json!(name);
                }
                differs.into_iter().for_each(|(key, value)| told[key] = value);
                lists.add("changed", told);
            }
        }
    }
    (out["features"], out["sketches"], out["parameters"]) = (features.told(), sketches.told(), parameters.told());
    if let Some(materials) = materials(before, after, pulled) {
        out["materials"] = materials;
    }
    if !(before.rules.is_empty() && after.rules.is_empty()) {
        out["sheet_metal_rules"] = rules(before, after, pulled);
    }
}

/// What differs in the list of materials, and in what components were given for new bodies.
fn materials(before: &Document, after: &Document, pulled: bool) -> Option<Json> {
    let mut lists = Lists::default();
    let of = |density: f64| format!("{density} kg/m³");
    for m in before.all_materials().iter().filter(|m| after.density(&m.name).is_none()) {
        lists.set("removed", &m.name, of(m.density));
    }
    for m in after.all_materials() {
        match before.density(&m.name) {
            None => lists.set("added", &m.name, of(m.density)),
            Some(was) if !near_density(was, m.density) => {
                lists.set("changed", &m.name, format!("{} -> {}", of(was), of(m.density)));
            }
            Some(_) => lists.same += 1,
        }
    }
    for c in &after.components {
        let was = before.components.iter().find(|b| if pulled { b.name == c.name } else { b.id == c.id });
        let (was, now) = (was.map_or(STEEL, |was| before.material_in(&was.id)), after.material_in(&c.id));
        if was != now {
            lists.set("new_bodies_in", &c.name, format!("{was} -> {now}"));
        }
    }
    (!lists.lists.is_empty()).then(|| lists.told())
}

/// What was changed in the rules of sheet metal, by the names they have in the file, and which components follow others.
fn rules(before: &Document, after: &Document, pulled: bool) -> Json {
    let mut lists = Lists::default();
    let by_id = |a: &Rule, b: &Rule| !pulled && a.id == b.id;
    let by_name = |a: &Rule, b: &Rule| a.name == b.name;
    for (i, j) in pairs(&before.rules, &after.rules, &[&by_id, &by_name]) {
        match (i.map(|i| &before.rules[i]), j.map(|j| &after.rules[j])) {
            (Some(was), Some(now)) => {
                let [old, new] = [was, now].map(|rule| flat(&json!(rule)));
                let differs = old.iter().filter(|(key, value)| key.as_str() != "id" && new.get(*key) != Some(value));
                let set: Map<String, Json> =
                    differs.map(|(key, value)| (key.clone(), json!(format!("{value} -> {}", new[key])))).collect();
                if set.is_empty() {
                    lists.same += 1;
                } else {
                    lists.set("changed", &now.name, set);
                }
            }
            (None, Some(now)) => lists.add("added", json!(now.name)),
            (Some(was), None) => lists.add("removed", json!(was.name)),
            (None, None) => {}
        }
    }
    for now in &after.components {
        let name = |doc: &Document| doc.rule(&now.id).map(|rule| (rule.id.clone(), rule.name.clone()));
        if let (true, Some((old, was)), Some((new, is))) = (!pulled, name(before), name(after))
            && old != new
        {
            lists.set("followed", &now.name, format!("{was} -> {is}"));
        }
    }
    lists.told()
}

/// What is in the parts of an object, with `relief.depth` for the depth of its relief.
fn flat(json: &Json) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (key, value) in json.as_object().into_iter().flatten() {
        match value {
            Json::Object(_) => out.extend(flat(value).into_iter().map(|(inner, v)| (format!("{key}.{inner}"), v))),
            Json::String(text) => _ = out.insert(key.clone(), text.clone()),
            other => _ = out.insert(key.clone(), other.to_string()),
        }
    }
    out
}

/// What was changed in a feature itself: its dimensions, as `set`, and what else there is to it.
fn changes(
    before: &Feature,
    after: &Feature,
    [was, now]: &[Definition; 2],
    renames: &Renames,
    models: [Option<&Model>; 2],
    pulled: bool,
) -> Map<String, Json> {
    let mut out = Map::new();
    let mut set = json!({});
    for (_, name, expression) in &now.quantities {
        let old = was.quantities.iter().find(|(_, old, _)| renames.apply(old) == *name);
        if let Some((_, _, old)) = old.filter(|(_, _, old)| renames.apply(old) != *expression) {
            set[name] = json!(format!("{old} -> {expression}"));
        }
    }
    if set != json!({}) {
        out.insert("set".into(), set);
    }
    if before.suppressed != after.suppressed {
        out.insert("suppressed".into(), json!(after.suppressed));
    }
    if pulled {
        return out;
    }
    let keys = |json: &Json| json.as_object().map_or(Vec::new(), |map| map.keys().cloned().collect());
    let all: BTreeSet<String> = keys(&was.rest).into_iter().chain(keys(&now.rest)).collect();
    let mut parts: BTreeSet<String> = all.into_iter().filter(|key| was.rest.get(key) != now.rest.get(key)).collect();
    if let (What::Sketch(old), What::Sketch(new)) = (&before.what, &after.what) {
        let values = |model: Option<&Model>, of: &Definition| -> Option<Vec<f64>> {
            of.quantities.iter().map(|(_, name, _)| Some(model?.value(name)?.0)).collect()
        };
        if values(models[0], was) == values(models[1], now) {
            parts.extend(redrawn(old, new).map(str::to_owned));
        }
    }
    if !parts.is_empty() {
        out.insert("changed".into(), json!(parts));
    }
    out
}

/// Whether a part is pinned in one document and not in the other, for a joint that both have or at the end.
fn pinned_otherwise(part: &Feature, before: &Document, after: &Document) -> bool {
    let joints = before.timeline.iter().enumerate().filter(|(_, f)| matches!(f.what, What::Joint(_)));
    let mut counts = joints.filter_map(|(i, f)| Some((i, after.position(&f.id)?)));
    let differs = |(was, now)| before.pinned(&part.id, was) != after.pinned(&part.id, now);
    counts.any(differs) || differs((before.timeline.len(), after.timeline.len()))
}

/// What was drawn otherwise in a sketch, for one whose dimensions have not changed. What is projected
/// into it follows edges, and may take the rest with it.
fn redrawn(before: &Sketch, after: &Sketch) -> impl Iterator<Item = &'static str> {
    const NEAR: f64 = 1e-6;
    let projected = after.curves.iter().any(|curve| curve.projected.is_some());
    let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) > NEAR;
    let radii = |sketch: &Sketch, id: &str| match sketch.curve(id)?.shape {
        Shape::Circle { radius, .. } => Some([radius, 0.0]),
        Shape::Ellipse { major, minor, .. } | Shape::EllipseArc { major, minor, .. } => {
            Some([major[0].hypot(major[1]), minor])
        }
        _ => None,
    };
    let points = after.points.iter().any(|p| before.point(&p.id).is_some_and(|q| far(p.at, q.at)));
    let radii = after.curves.iter().any(|curve| {
        let (a, b) = (radii(before, &curve.id), radii(after, &curve.id));
        a.zip(b).is_some_and(|(a, b)| far(a, b))
    });
    [("points", points), ("radii", radii)].into_iter().filter(move |(_, is)| *is && !projected).map(|(what, _)| what)
}
