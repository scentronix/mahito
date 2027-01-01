//! Distances between parts, and what they have in common.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use mahito_kernel::math::WELD;
use mahito_kernel::{Bounds, Brep, Extent, Frame, Nearest, Overlap, Shape, Solid, nearest, overlap};
use mahito_model::material::STEEL_DENSITY;
use mahito_script::{Failure, Value};

use crate::brep::no_path;
use crate::{Args, Got, Obj, Path, Site, State, needs_fusion};

/// Something to measure from, where it stands.
struct Part {
    path: Path,
    body: String,
    brep: Arc<Brep>,
    extent: Extent,
    shape: OnceCell<Shape>,
    solid: OnceCell<Solid>,
}

impl Part {
    fn new(path: Path, body: String, brep: Arc<Brep>, extent: Extent) -> Part {
        Part { path, body, brep, extent, shape: OnceCell::new(), solid: OnceCell::new() }
    }

    fn shape(&self) -> &Shape {
        self.shape.get_or_init(|| Shape::new(self.brep.clone(), self.extent))
    }
}

/// Two bodies of a component, each with where it is in that.
pub(crate) type Pair = [(Vec<String>, String); 2];

/// What they have in common or why that is unknown, and where the component was then.
pub(crate) type Common = (Frame, Result<Overlap, String>);

impl State {
    /// The bodies, or the face or edge, that an argument stands for.
    fn measurable(&mut self, args: &Args, i: usize) -> Got<Vec<Part>> {
        let wanted = "a BRepBody or an Occurrence";
        let obj = self.obj(args, i, wanted)?;
        let parts = match &obj {
            Obj::Face(site, f) => {
                let (site, f) = self.current_face(site, *f)?;
                vec![Part::new(site.path, site.body.to_string(), site.brep, Extent::Face(f))]
            }
            Obj::Edge(site, e) => {
                let (site, e) = self.current_edge(site, *e)?;
                vec![Part::new(site.path, site.body.to_string(), site.brep, Extent::Edge(e))]
            }
            Obj::Body(..) | Obj::Occurrence(_) => self.bodies_in(&obj)?,
            _ => return Err(needs_fusion("Measuring from anything but a body, an occurrence, a face or an edge")),
        };
        if parts.is_empty() { Err(args.wrong(i, "something with a body in it")) } else { Ok(parts) }
    }

    fn bodies_in(&mut self, obj: &Obj) -> Got<Vec<Part>> {
        let list = match obj {
            Obj::Body(path, id) => vec![(path.clone(), id.to_string(), self.site(path, id)?.brep)],
            Obj::Occurrence(path) => self.solids(&self.component_at(path), path)?,
            _ => Vec::new(),
        };
        Ok(list.into_iter().map(|(path, body, brep)| Part::new(path, body, brep, Extent::Whole)).collect())
    }

    /// The body as it was made, before its points went to their exact places: what cuts well.
    fn solid_of<'a>(&self, part: &'a Part) -> Got<&'a Solid> {
        if part.solid.get().is_none() {
            let body = self.model.body(&part.body);
            let body = body.ok_or_else(|| Failure::new("LOST_REFERENCE", "The body is no longer in the design."))?;
            let _ = part.solid.set(body.solid.moved(&self.frame_at(&part.path)));
        }
        Ok(part.solid.get().expect("it was just set"))
    }

    /// What two parts have in common. Two in one component have the same in every place where that is, so it is only
    /// worked out in the first, until the model changes.
    fn in_common(&mut self, a: &Part, b: &Part) -> Got<Overlap> {
        if self.common.0 != self.revision {
            self.common = (self.revision, HashMap::new());
        }
        // In one order whichever was given first, so that the answer is one too.
        let (p, q) = if (&a.path, &a.body) < (&b.path, &b.body) { (a, b) } else { (b, a) };
        let shared = p.path.iter().zip(q.path.iter()).take_while(|(a, b)| a == b).count();
        let place = self.frame_at(&p.path[..shared]);
        let pair = [p, q].map(|part| (part.path[shared..].to_vec(), part.body.clone()));
        if p.brep.solid.open.is_some() || q.brep.solid.open.is_some() {
            return Err(needs_fusion("The interference of a surface body"));
        }
        if !self.common.1.contains_key(&pair) {
            let found = overlap(p.shape(), q.shape(), [self.solid_of(p)?, self.solid_of(q)?]);
            self.common.1.insert(pair.clone(), (place, found.map_err(|e| e.to_string())));
        }
        let (first, found) = &self.common.1[&pair];
        match found {
            Ok(Overlap::Part(brep)) if *first != place => {
                let on = place.then(&first.inverse());
                Ok(Overlap::Part(Box::new(Brep::of(&brep.solid.moved(&on)))))
            }
            Ok(found) => Ok(found.clone()),
            Err(e) => {
                let (a, b) = (self.full_name(a), self.full_name(b));
                let message = format!("What {a} and {b} have in common could not be worked out: {e}");
                Err(Failure::new("MODEL_ERROR", message)
                    .hint("Fusion may be able to: `ma push`, then `ma fusion interference`."))
            }
        }
    }

    /// A body's name with where it is, as `ma measure` gives it: `lid:1/Body1`.
    fn full_name(&self, part: &Part) -> String {
        let body = self.model.doc.bodies.get(&part.body).cloned().unwrap_or_default();
        let names = (1..=part.path.len()).filter_map(|n| self.name_of(&Obj::Occurrence(part.path[..n].into())));
        let path = names.collect::<Vec<_>>().join("+");
        if path.is_empty() { body } else { format!("{path}/{body}") }
    }

    pub(crate) fn call_measure(&mut self, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        Ok(match (obj, name) {
            (Obj::Measurer, "measureMinimumDistance") => {
                let (one, two) = (self.measurable(args, 0)?, self.measurable(args, 1)?);
                let mut best: Option<Nearest> = None;
                for a in &one {
                    for b in &two {
                        let within = best.map_or(f64::INFINITY, |n| n.distance);
                        best = nearest(a.shape(), b.shape(), within).or(best);
                    }
                }
                let mut found = best.ok_or_else(|| Failure::new("INTERNAL", "No distance was found."))?;
                // Two points this close are one point.
                if found.distance < WELD {
                    found.distance = 0.0;
                }
                Some(self.put(Obj::Measured(found)))
            }
            (Obj::Measurer, "getOrientedBoundingBox") => {
                let (long, wide) = (self.vector(args, 1)?, self.vector(args, 2)?);
                if long.len() < WELD || wide.len() < WELD || long.unit().dot(wide.unit()).abs() > 1e-6 {
                    return Err(args.wrong(2, "a Vector3D square to the first"));
                }
                let (x, y) = (long.unit(), wide.unit());
                let axes = [x, y, x.cross(y)];
                let parts = match self.obj(args, 0, "a BRepBody, a BRepFace or a BRepEdge")? {
                    Obj::Loose(brep) => vec![brep.reach(Extent::Whole, axes)],
                    Obj::Face(site, f) if site.loose() => vec![site.brep.reach(Extent::Face(f), axes)],
                    Obj::Edge(site, e) if site.loose() => vec![site.brep.reach(Extent::Edge(e), axes)],
                    Obj::Occurrence(_) => return Err(args.wrong(0, "a BRepBody, a BRepFace or a BRepEdge")),
                    _ => self.measurable(args, 0)?.iter().map(|p| p.brep.reach(p.extent, axes)).collect(),
                };
                let round = parts.iter().fold(Bounds::EMPTY, |all, one| all.join(one));
                Some(self.put(Obj::Turned(round, axes)))
            }
            (Obj::Design, "createInterferenceInput") => {
                let wanted = "an ObjectCollection of bodies and occurrences";
                let entities = self.objs(args, 0, wanted)?;
                if entities.len() < 2 || !entities.iter().all(|e| matches!(e, Obj::Body(..) | Obj::Occurrence(_))) {
                    return Err(args.wrong(0, &format!("{wanted}, two or more")));
                }
                Some(self.put(Obj::Suspects(entities)))
            }
            (Obj::Design, "analyzeInterference") => {
                let Obj::Suspects(entities) = self.obj(args, 0, "an InterferenceInput")? else {
                    return Err(args.wrong(0, "an InterferenceInput"));
                };
                let parts: Vec<Vec<Part>> = entities.iter().map(|e| self.bodies_in(e)).collect::<Got<_>>()?;
                let mut found = Vec::new();
                for i in 0..parts.len() {
                    for j in i + 1..parts.len() {
                        for (a, b) in parts[i].iter().flat_map(|a| parts[j].iter().map(move |b| (a, b))) {
                            if (&a.path, &a.body) == (&b.path, &b.body) || !a.brep.bounds.touches(&b.brep.bounds, WELD)
                            {
                                continue;
                            }
                            let brep = match self.in_common(a, b)? {
                                Overlap::Nothing => continue,
                                Overlap::Part(brep) => Some(Arc::new(*brep)),
                                Overlap::Thin => None,
                            };
                            // As Fusion has them: in their own components, without where those are.
                            let bodies = [a, b].map(|part| Obj::Body(Path::from([]), part.body.as_str().into()));
                            found.push(Obj::Overlap(Box::new(bodies), brep));
                        }
                    }
                }
                Some(self.fixed("fusion.InterferenceResults", found))
            }
            (Obj::Loose(brep), "pointContainment") => {
                let p = self.point(args, 0)?;
                Some(crate::brep::containment(brep, p).into())
            }
            (Obj::Loose(_), _) => return Err(needs_fusion("Placing a body that is in no component")),
            _ => None,
        })
    }

    pub(crate) fn get_measured(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        let made = match (obj, prop) {
            (Obj::Measured(found), "value") => return Ok(Some(found.distance.into())),
            (Obj::Measured(found), "positionOne") => Obj::Point(found.points[0]),
            (Obj::Measured(found), "positionTwo") => Obj::Point(found.points[1]),
            (Obj::Turned(round, _), "length") => return Ok(Some((round.max - round.min).x.into())),
            (Obj::Turned(round, _), "width") => return Ok(Some((round.max - round.min).y.into())),
            (Obj::Turned(round, _), "height") => return Ok(Some((round.max - round.min).z.into())),
            (Obj::Turned(round, [x, y, z]), "centerPoint") => {
                let at = round.centre();
                Obj::Point(*x * at.x + *y * at.y + *z * at.z)
            }
            (Obj::Turned(_, axes), "lengthDirection") => Obj::Vector(axes[0]),
            (Obj::Turned(_, axes), "widthDirection") => Obj::Vector(axes[1]),
            (Obj::Turned(_, axes), "heightDirection") => Obj::Vector(axes[2]),
            (Obj::Suspects(_), "areCoincidentFacesIncluded") => return Ok(Some(false.into())),
            (Obj::Overlap(pair, _), "entityOne") => pair[0].clone(),
            (Obj::Overlap(pair, _), "entityTwo") => pair[1].clone(),
            (Obj::Overlap(_, Some(brep)), "interferenceBody") => Obj::Loose(brep.clone()),
            (Obj::Overlap(_, None), "interferenceBody") => {
                let message =
                    "They overlap, but by too little to tell how much: thinner than round faces can be cut to.";
                return Err(Failure::new("MODEL_ERROR", message)
                    .hint("Fusion may be able to: `ma push`, then `ma fusion interference`."));
            }
            (Obj::Loose(brep), _) => match prop {
                "name" => return Ok(Some("".into())),
                "volume" => return Ok(Some(brep.volume.into())),
                "area" => return Ok(Some(brep.area.into())),
                "isSolid" => return Ok(Some(brep.solid.open.is_none().into())),
                "isLightBulbOn" | "isVisible" | "isSheetMetal" => return Ok(Some(false.into())),
                "boundingBox" | "preciseBoundingBox" => Obj::Bounds(brep.bounds),
                "physicalProperties" => {
                    let density = STEEL_DENSITY / 1e6;
                    Obj::Mass { density, volume: brep.volume, area: brep.area, centre: brep.centre }
                }
                "material" | "parentComponent" | "assemblyContext" | "nativeObject" => return Ok(Some(Value::Null)),
                "faces" | "edges" | "vertices" => {
                    let site = Site { path: no_path(), body: "".into(), brep: brep.clone(), own: Arc::from([]) };
                    return Ok(Some(self.borders(&site, prop)));
                }
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }
}
