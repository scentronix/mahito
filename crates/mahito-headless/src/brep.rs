//! Bodies and what bounds them.

use std::sync::Arc;

use mahito_kernel::brep::edges_at;
use mahito_kernel::{Brep, EdgeCurve, Frame, Nurbs, Surface, V2, V3, tangent_chain, v2};
use mahito_model::ModelError;
use mahito_model::doc::{EdgeRef, FaceRef, ROOT, What};
use mahito_model::eval::{axis_way, edge_ref, face_ref, find_edge, follow_edge, follow_face, ring_way};
use mahito_script::{Failure, Value};

use crate::geometry::Curve3;
use crate::{Args, Got, List, Obj, Path, Site, State, failure, needs_fusion};

pub(crate) fn no_path() -> Path {
    Arc::from([])
}

impl State {
    /// The component at the end of a path.
    pub fn component_at(&self, path: &[String]) -> String {
        path.last()
            .and_then(|id| match &self.model.doc.feature(id)?.what {
                What::Occurrence(o) => Some(o.places.clone()),
                _ => None,
            })
            .unwrap_or_else(|| ROOT.to_owned())
    }

    /// The component a body belongs to: that of the feature that made it.
    pub fn home(&self, body: &str) -> String {
        self.component_of(body.split(':').next().unwrap_or_default())
    }

    /// Where the end of a path stands, seen from its beginning.
    pub fn frame_at(&self, path: &[String]) -> Frame {
        path.iter().fold(Frame::WORLD, |at, id| at.then(&self.model.place(id)))
    }

    fn body(&self, id: &str) -> Got<Arc<mahito_model::Body>> {
        let gone = || Failure::new("LOST_REFERENCE", "The body is no longer in the design.");
        self.model.body(id).cloned().ok_or_else(gone)
    }

    /// A body as it is now, where a path puts it.
    pub fn site(&mut self, path: &Path, body: &str) -> Got<Site> {
        let found = self.body(body)?;
        let frame = self.frame_at(path);
        let brep = if frame == Frame::WORLD {
            found.brep().clone()
        } else {
            let key = (Arc::as_ptr(&found.solid) as usize, frame.matrix().map(f64::to_bits));
            // The solid is kept with it, so its address stays its own.
            let made = || (found.solid.clone(), Arc::new(Brep::of(&found.solid.moved(&frame))));
            self.placed.entry(key).or_insert_with(made).1.clone()
        };
        let own = self.model.bodies().iter().filter(|b| b.component == found.component).cloned().collect();
        Ok(Site { path: path.clone(), body: body.into(), brep, own })
    }

    /// The face as a feature refers to it, in its component's coordinates.
    pub fn face_of(&self, site: &Site, i: usize) -> FaceRef {
        face_ref(site.own.iter(), &site.brep, i, &self.frame_at(&site.path).inverse())
    }

    pub fn edge_of(&self, site: &Site, i: usize) -> EdgeRef {
        edge_ref(site.own.iter(), &site.brep, i, &self.frame_at(&site.path).inverse())
    }

    fn placed_brep(&self, path: &Path, body: &Arc<mahito_model::Body>) -> Arc<Brep> {
        let frame = self.frame_at(path);
        if frame == Frame::WORLD {
            return body.brep().clone();
        }
        let key = (Arc::as_ptr(&body.solid) as usize, frame.matrix().map(f64::to_bits));
        match self.placed.get(&key) {
            Some((_, brep)) => brep.clone(),
            None => Arc::new(Brep::of(&body.solid.moved(&frame))),
        }
    }

    /// A face a script has held on to, in the design as it is now.
    pub fn current_face(&self, site: &Site, i: usize) -> Got<(Site, usize)> {
        site.in_design()?;
        let component = self.home(&site.body);
        let own = self.model.bodies().iter().filter(|b| b.component == component);
        if let Some(body) = own.clone().find(|b| *b.id == *site.body) {
            let brep = self.placed_brep(&site.path, body);
            if Arc::ptr_eq(&brep, &site.brep) {
                return Ok((site.clone(), i));
            }
        }
        let lost = || Failure::new("LOST_REFERENCE", "The face is no longer in the design.");
        let (body, f) = follow_face(&site.own, own.clone(), &self.face_of(site, i)).ok_or_else(lost)?;
        let brep = self.placed_brep(&site.path, body);
        Ok((Site { path: site.path.clone(), body: body.id.as_str().into(), brep, own: own.cloned().collect() }, f))
    }

    pub fn current_edge(&self, site: &Site, i: usize) -> Got<(Site, usize)> {
        site.in_design()?;
        let component = self.home(&site.body);
        let own = self.model.bodies().iter().filter(|b| b.component == component);
        if let Some(body) = own.clone().find(|b| *b.id == *site.body) {
            let brep = self.placed_brep(&site.path, body);
            if Arc::ptr_eq(&brep, &site.brep) {
                return Ok((site.clone(), i));
            }
        }
        let lost = || Failure::new("LOST_REFERENCE", "The edge is no longer in the design.");
        let (body, e) = follow_edge(&site.own, own.clone(), &self.edge_of(site, i)).ok_or_else(lost)?;
        let brep = self.placed_brep(&site.path, body);
        Ok((Site { path: site.path.clone(), body: body.id.as_str().into(), brep, own: own.cloned().collect() }, e))
    }

    /// A vertex a script has held on to: where the edges that met in it meet now. If no two of them
    /// still do, it is gone.
    pub fn current_vertex(&self, site: &Site, v: usize) -> Got<(Site, usize)> {
        site.in_design()?;
        let was = site.brep.vertices[v];
        let mut met: Vec<(Site, u32, usize)> = Vec::new();
        let edges = edges_at(&site.brep, v as u32);
        let enough = edges.len().min(2);
        for e in edges {
            let Ok((now, i)) = self.current_edge(site, e as usize) else { continue };
            if Arc::ptr_eq(&now.brep, &site.brep) {
                return Ok((site.clone(), v));
            }
            let mut ends = now.brep.edges[i].vertices.to_vec();
            ends.dedup();
            for end in ends {
                match met.iter_mut().find(|(s, w, _)| *w == end && s.body == now.body) {
                    Some((_, _, n)) => *n += 1,
                    None => met.push((now.clone(), end, 1)),
                }
            }
        }
        let far = |(s, w, _): &(Site, u32, usize)| s.brep.vertices[*w as usize].dist(was);
        met.into_iter()
            .filter(|(_, _, n)| *n >= enough)
            .min_by(|p, q| q.2.cmp(&p.2).then(far(p).total_cmp(&far(q))))
            .map(|(site, w, _)| (site, w as usize))
            .ok_or_else(|| Failure::new("LOST_REFERENCE", "The vertex is no longer in the design."))
    }

    pub(crate) fn get_brep(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        match obj {
            Obj::Body(path, id) => self.get_body(path, id, prop),
            Obj::Face(site, i) => {
                let (site, i) = if site.loose() { (site.clone(), *i) } else { self.current_face(site, *i)? };
                Ok(self.get_face(&site, i, prop))
            }
            Obj::Edge(site, i) => {
                let (site, i) = if site.loose() { (site.clone(), *i) } else { self.current_edge(site, *i)? };
                self.get_edge(&site, i, prop)
            }
            Obj::Vertex(site, v) => {
                let (site, v) = if site.loose() { (site.clone(), *v) } else { self.current_vertex(site, *v)? };
                Ok(self.get_vertex(&site, v, prop))
            }
            Obj::Loop(site, f, l) => {
                let edges = site.brep.faces[*f].loops[*l].iter().map(|(e, _)| Obj::Edge(site.clone(), *e as usize));
                let edges: Vec<Obj> = edges.collect();
                Ok(Some(match prop {
                    "isOuter" => (*l == 0).into(),
                    "edges" => self.fixed("fusion.BRepEdges", edges),
                    "face" => self.put(Obj::Face(site.clone(), *f)),
                    _ => return Ok(None),
                }))
            }
            Obj::Evaluator(site, i) if prop == "area" => {
                let (site, i) = self.current_face(site, *i)?;
                Ok(Some(site.brep.faces[i].area.into()))
            }
            _ => Ok(None),
        }
    }

    fn get_body(&mut self, path: &Path, id: &Arc<str>, prop: &str) -> Got<Option<Value>> {
        self.body(id)?;
        let made = match prop {
            "name" => return Ok(Some(self.model.doc.bodies.get(&**id).cloned().unwrap_or_default().into())),
            "isLightBulbOn" | "isVisible" => return Ok(Some(true.into())),
            "isSolid" => return Ok(Some(self.body(id)?.solid.open.is_none().into())),
            "isSheetMetal" => return self.is_sheet(id).map(|is| Some(is.into())),
            "material" => self.body_material(id),
            "parentComponent" => Obj::Component(self.home(id)),
            "assemblyContext" if path.is_empty() => return Ok(Some(Value::Null)),
            "assemblyContext" => Obj::Occurrence(path.clone()),
            "nativeObject" if path.is_empty() => return Ok(Some(Value::Null)),
            "nativeObject" => Obj::Body(no_path(), id.clone()),
            _ => return self.get_shape(path, id, prop),
        };
        Ok(Some(self.put(made)))
    }

    /// What of a body has to be measured. That takes long on a large one, and what it is called and made of is read
    /// after every script, so those do without.
    fn get_shape(&mut self, path: &Path, id: &Arc<str>, prop: &str) -> Got<Option<Value>> {
        let site = self.site(path, id)?;
        let brep = site.brep.clone();
        let made = match prop {
            "volume" => return Ok(Some(brep.volume.into())),
            "area" => return Ok(Some(brep.area.into())),
            "faces" | "edges" | "vertices" => return Ok(Some(self.borders(&site, prop))),
            "boundingBox" | "preciseBoundingBox" => Obj::Bounds(brep.bounds),
            "physicalProperties" => {
                let density = if brep.solid.open.is_some() { 0.0 } else { self.kg_per_cm3(id) };
                Obj::Mass { density, volume: brep.volume, area: brep.area, centre: brep.centre }
            }
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    /// The faces, edges or vertices of a body.
    pub(crate) fn borders(&mut self, site: &Site, prop: &str) -> Value {
        let brep = &site.brep;
        let (class, list): (_, Vec<Obj>) = match prop {
            "faces" => ("fusion.BRepFaces", (0..brep.faces.len()).map(|i| Obj::Face(site.clone(), i)).collect()),
            "edges" => ("fusion.BRepEdges", (0..brep.edges.len()).map(|i| Obj::Edge(site.clone(), i)).collect()),
            _ => ("fusion.BRepVertices", (0..brep.vertices.len()).map(|i| Obj::Vertex(site.clone(), i)).collect()),
        };
        self.fixed(class, list)
    }

    /// The axis of a round face, if it points the other way than in the model. There that of a cone goes away from its
    /// tip, and a mirror does not turn one over.
    pub(crate) fn turned_axis(&self, brep: &Brep, i: usize) -> Option<V3> {
        let (_, axis) = brep.surface(i).axis()?;
        let way = axis_way(&self.model, brep, i).or_else(|| ring_way(&self.model, brep, i));
        way.filter(|way| way.dot(axis) < 0.0)
    }

    fn get_face(&mut self, site: &Site, i: usize, prop: &str) -> Option<Value> {
        let brep = site.brep.clone();
        let face = &brep.faces[i];
        let edges = || face.loops.iter().flatten().map(|(e, _)| *e as usize);
        let made = match prop {
            "area" => return Some(face.area.into()),
            "tempId" => return Some((i as f64).into()),
            "centroid" => Obj::Point(face.centroid),
            "pointOnFace" => Obj::Point(face.inside),
            "geometry" => {
                let mut made = surface_of(&brep, i);
                if let (Obj::Surface { frame, .. }, Some(way)) = (&mut made, self.turned_axis(&brep, i)) {
                    *frame = Frame::from_normal(frame.o, way);
                }
                made
            }
            "evaluator" => Obj::Evaluator(site.clone(), i),
            "edges" => {
                let mut seen: Vec<usize> = Vec::new();
                edges().for_each(|e| {
                    if !seen.contains(&e) {
                        seen.push(e)
                    }
                });
                let list = seen.into_iter().map(|e| Obj::Edge(site.clone(), e)).collect();
                return Some(self.fixed("fusion.BRepEdges", list));
            }
            "vertices" => {
                let mut seen: Vec<usize> = Vec::new();
                for v in edges().flat_map(|e| brep.edges[e].vertices) {
                    if !seen.contains(&(v as usize)) {
                        seen.push(v as usize);
                    }
                }
                let list = seen.into_iter().map(|v| Obj::Vertex(site.clone(), v)).collect();
                return Some(self.fixed("fusion.BRepVertices", list));
            }
            "loops" => {
                let list = (0..face.loops.len()).map(|l| Obj::Loop(site.clone(), i, l)).collect();
                return Some(self.fixed("fusion.BRepLoops", list));
            }
            "boundingBox" => {
                let points = face.facets.iter().flat_map(|f| brep.solid.facets[*f as usize].loops.iter().flatten());
                Obj::Bounds(mahito_kernel::Bounds::of(points.map(|p| brep.solid.points[*p as usize])))
            }
            "tangentiallyConnectedFaces" => {
                let list = smooth_neighbours(&brep, i).into_iter().map(|f| Obj::Face(site.clone(), f)).collect();
                return Some(self.fixed("fusion.BRepFaces", list));
            }
            _ => return self.get_shared(site, Obj::Face(native(site), i), prop),
        };
        Some(self.put(made))
    }

    /// What faces and edges have in common.
    fn get_shared(&mut self, site: &Site, part: Obj, prop: &str) -> Option<Value> {
        let made = match prop {
            "body" if site.loose() => Obj::Loose(site.brep.clone()),
            "body" => Obj::Body(site.path.clone(), site.body.clone()),
            "assemblyContext" | "nativeObject" if site.path.is_empty() => return Some(Value::Null),
            "assemblyContext" => Obj::Occurrence(site.path.clone()),
            "nativeObject" => match part {
                Obj::Face(_, i) => {
                    let own = self.site(&no_path(), &site.body).ok()?;
                    Obj::Face(own, i)
                }
                Obj::Edge(_, i) => {
                    let own = self.site(&no_path(), &site.body).ok()?;
                    let e =
                        find_edge(self.model.bodies().iter().filter(|b| *b.id == *site.body), &self.edge_of(site, i))?
                            .1;
                    Obj::Edge(own, e)
                }
                Obj::Vertex(_, v) => {
                    let own = self.site(&no_path(), &site.body).ok()?;
                    let at = self.frame_at(&site.path).inverse().point(site.brep.vertices[v]);
                    let v = nearest(&own.brep.vertices, at)?;
                    Obj::Vertex(own, v)
                }
                _ => return None,
            },
            _ => return None,
        };
        Some(self.put(made))
    }

    fn get_edge(&mut self, site: &Site, i: usize, prop: &str) -> Got<Option<Value>> {
        let brep = site.brep.clone();
        let edge = &brep.edges[i];
        let made = match prop {
            "length" => return Ok(Some(edge.length.into())),
            "geometry" => Obj::Curve(curve_of(&brep, i)?),
            "startVertex" => Obj::Vertex(site.clone(), edge.vertices[0] as usize),
            "endVertex" => Obj::Vertex(site.clone(), edge.vertices[1] as usize),
            "pointOnEdge" => Obj::Point(edge.middle()),
            "faces" => {
                let mut faces = edge.faces.to_vec();
                faces.dedup();
                let list = faces.into_iter().map(|f| Obj::Face(site.clone(), f as usize)).collect();
                return Ok(Some(self.fixed("fusion.BRepFaces", list)));
            }
            "boundingBox" => Obj::Bounds(mahito_kernel::Bounds::of(edge.points.iter().copied())),
            "tangentiallyConnectedEdges" => {
                let chain = tangent_chain(&brep, &[i as u32]);
                let list = chain.into_iter().map(|e| Obj::Edge(site.clone(), e as usize)).collect();
                return Ok(Some(self.fixed("fusion.BRepEdges", list)));
            }
            _ => return Ok(self.get_shared(site, Obj::Edge(site.clone(), i), prop)),
        };
        Ok(Some(self.put(made)))
    }

    fn get_vertex(&mut self, site: &Site, v: usize, prop: &str) -> Option<Value> {
        let brep = site.brep.clone();
        let edges: Vec<usize> =
            (0..brep.edges.len()).filter(|e| brep.edges[*e].vertices.contains(&(v as u32))).collect();
        let made = match prop {
            "geometry" => Obj::Point(brep.vertices[v]),
            "edges" => {
                let list = edges.into_iter().map(|e| Obj::Edge(site.clone(), e)).collect();
                return Some(self.fixed("fusion.BRepEdges", list));
            }
            "faces" => {
                let mut faces: Vec<u32> = edges.iter().flat_map(|e| brep.edges[*e].faces).collect();
                faces.sort_unstable();
                faces.dedup();
                let list = faces.into_iter().map(|f| Obj::Face(site.clone(), f as usize)).collect();
                return Some(self.fixed("fusion.BRepFaces", list));
            }
            _ => return self.get_shared(site, Obj::Vertex(site.clone(), v), prop),
        };
        Some(self.put(made))
    }

    pub(crate) fn call_brep(&mut self, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        Ok(match (obj, name) {
            // However accurate it is asked to be, it is exact.
            (Obj::Body(path, id), "getPhysicalProperties") => self.get_body(path, id, "physicalProperties")?,
            (Obj::Component(id), "getPhysicalProperties") => self.whole(id, &no_path(), "physicalProperties")?,
            (Obj::Body(path, id), "getBendFaces") => {
                let site = self.site(path, id)?;
                Some(self.bend_faces(&site)?)
            }
            (Obj::Body(path, id), "pointContainment") => {
                let p = self.point(args, 0)?;
                let brep = self.site(path, id)?.brep;
                Some(containment(&brep, p).into())
            }
            (Obj::Component(_), "createBRepEdgeProfile") => {
                let wanted = "an edge, or an ObjectCollection of edges";
                for edge in self.objs(args, 0, wanted)? {
                    let Obj::Edge(site, e) = edge else { return Err(args.wrong(0, wanted)) };
                    if site.brep.edges[e].rim.is_none() {
                        let why = "An edge between two faces is no profile: it has to be a free edge.";
                        return Err(failure(ModelError::new("MODEL_ERROR", why)));
                    }
                }
                return Err(needs_fusion("A profile from the edges of a surface").hint(
                    "Draw the edge in a sketch, for instance with `sketch.project`, and take `component.createOpenProfile`.",
                ));
            }
            (Obj::Component(component), "createOpenProfile") => Some(self.new_open_profile(component, args)?),
            (Obj::Component(component), "findBRepUsingPoint") => {
                let (p, kind) = (self.point(args, 0)?, args.index(1)?);
                let reach = args.get(2).map_or(Ok(1e-6), |_| args.num(2))?.max(1e-6);
                let mut found = Vec::new();
                for id in self
                    .model
                    .bodies()
                    .iter()
                    .filter(|b| b.component == *component)
                    .map(|b| b.id.clone())
                    .collect::<Vec<_>>()
                {
                    let site = self.site(&no_path(), &id)?;
                    let brep = &site.brep;
                    if kind == 0 && (brep.face_at(p, reach).is_some() || brep.solid.contains(p)) {
                        found.push(Obj::Body(no_path(), id.as_str().into()));
                    }
                    found.extend(
                        (0..brep.faces.len())
                            .filter(|f| kind == 1 && brep.off_face(*f, p).is_some_and(|d| d < reach))
                            .map(|f| Obj::Face(site.clone(), f)),
                    );
                    let near = |e: &usize| kind == 2 && brep.edges[*e].distance(p) < reach;
                    found.extend((0..brep.edges.len()).filter(near).map(|e| Obj::Edge(site.clone(), e)));
                    let near = |v: &usize| kind == 3 && brep.vertices[*v].dist(p) < reach;
                    found.extend((0..brep.vertices.len()).filter(near).map(|v| Obj::Vertex(site.clone(), v)));
                }
                let found = found.into_iter().map(|obj| self.register(obj)).collect();
                Some(self.put(Obj::Group(found)))
            }
            (Obj::Face(site, i), "isPointOnFace") => {
                let reach = args.get(1).map_or(Ok(1e-6), |_| args.num(1))?;
                let p = self.point(args, 0)?;
                let (site, i) = self.current_face(site, *i)?;
                Some((site.brep.face_at(p, reach.max(1e-9)) == Some(i)).into())
            }
            (Obj::Evaluator(site, i), "getNormalAtPoint") => {
                let p = self.point(args, 0)?;
                let normal = self.put(Obj::Vector(site.brep.normal(*i, p)));
                // Python's way of handing back a success flag and the answer.
                Some(Value::List(vec![true.into(), normal]))
            }
            (Obj::Evaluator(site, i), "getParameterAtPoint")
                if let Surface::Cylinder { o, axis, r } = *site.brep.surface(*i) =>
            {
                // The first goes along with the axis of the model, in radii, and the second about the one that is told.
                let (off, told) = (self.point(args, 0)? - o, self.turned_axis(&site.brep, *i).unwrap_or(axis));
                let about = Frame::from_normal(o, told);
                let at = v2(off.dot(axis) / r, off.dot(about.y).atan2(off.dot(about.x)));
                Some(Value::List(vec![true.into(), self.put(Obj::Point2(at))]))
            }
            (Obj::Evaluator(site, i), _) => match site.brep.surface(*i).free() {
                Some(s) => self.evaluate(site, *i, s, name, args)?,
                None => return Err(crate::needs_fusion("Reading the parameters of a face that is not free-form")),
            },
            (Obj::Body(..) | Obj::Face(..) | Obj::Edge(..) | Obj::Vertex(..), "createForAssemblyContext") => {
                let Obj::Occurrence(path) = self.obj(args, 0, "an Occurrence")? else {
                    return Err(args.wrong(0, "an Occurrence"));
                };
                let body = match obj {
                    Obj::Body(_, body) => body.clone(),
                    Obj::Face(site, _) | Obj::Edge(site, _) | Obj::Vertex(site, _) => site.body.clone(),
                    _ => return Ok(None),
                };
                if self.home(&body) != self.component_at(&path) {
                    return Err(args.wrong(0, "an occurrence of the component it belongs to"));
                }
                let placed = self.site(&path, &body)?;
                let made = match obj {
                    Obj::Face(site, i) => {
                        let (site, i) = self.current_face(site, *i)?;
                        Obj::Face(placed, find_in(&site.brep, i))
                    }
                    Obj::Edge(site, i) => {
                        let (site, i) = self.current_edge(site, *i)?;
                        let middle = self.frame_at(&path).point(site.brep.edges[i].middle());
                        let edges = &placed.brep.edges;
                        let near = |e: &usize| edges[*e].middle().dist(middle);
                        let e = (0..edges.len()).min_by(|a, b| near(a).total_cmp(&near(b))).unwrap_or(i);
                        Obj::Edge(placed, e)
                    }
                    Obj::Vertex(site, v) => {
                        let (site, v) = self.current_vertex(site, *v)?;
                        let at = self.frame_at(&path).point(site.brep.vertices[v]);
                        let v = nearest(&placed.brep.vertices, at).unwrap_or(v);
                        Obj::Vertex(placed, v)
                    }
                    _ => Obj::Body(path, body),
                };
                Some(self.put(made))
            }
            _ => None,
        })
    }

    /// Between points of a free-form face and their parameters.
    fn evaluate(&mut self, site: &Site, i: usize, s: &Nurbs, name: &str, args: &Args) -> Got<Option<Value>> {
        let list = || match args.get(0) {
            Some(Value::List(items)) => Ok(items),
            _ => Err(args.wrong(0, "an array")),
        };
        let at = |state: &mut State, q: V2| state.put(Obj::Point(s.at(q.x, q.y).p));
        let answer = match name {
            "parametricRange" => {
                let ((u, to_u), (v, to_v)) = (s.range(0), s.range(1));
                return Ok(Some(self.put(Obj::Range(v2(u, v), v2(to_u, to_v)))));
            }
            "isParameterOnFace" => {
                let q = self.point2(args, 0)?;
                let inside = [q.x, q.y].iter().zip([s.range(0), s.range(1)]).all(|(t, (a, b))| (a..=b).contains(t));
                return Ok(Some((inside && site.brep.off_face(i, s.at(q.x, q.y).p).is_some()).into()));
            }
            "getPointAtParameter" => {
                let q = self.point2(args, 0)?;
                at(self, q)
            }
            "getPointsAtParameters" => {
                let mut points = Vec::new();
                for item in list()? {
                    let Value::Object(o) = item else { return Err(args.wrong(0, "an array of Point2D")) };
                    let Obj::Point2(q) = *self.at(o.handle)? else { return Err(args.wrong(0, "an array of Point2D")) };
                    points.push(at(self, q));
                }
                Value::List(points)
            }
            "getParameterAtPoint" => {
                let foot = s.foot(self.point(args, 0)?, None);
                self.put(Obj::Point2(v2(foot.u, foot.v)))
            }
            _ => return Ok(None),
        };
        Ok(Some(Value::List(vec![true.into(), answer])))
    }

    pub(crate) fn bodies_list(&mut self, path: Path) -> Value {
        let component = self.component_at(&path);
        self.put(Obj::List(List::Bodies(path, component)))
    }
}

/// Where a point is, as `PointContainment` has it: inside, on the surface or outside.
pub(crate) fn containment(brep: &Brep, p: V3) -> f64 {
    let bounds = mahito_kernel::Bounds::of([p].into_iter());
    if brep.face_at(p, 1e-6).is_some() {
        1.0
    } else if brep.bounds.touches(&bounds, 0.0) && brep.solid.contains(p) {
        0.0
    } else {
        2.0
    }
}

/// A moved solid keeps its faces in order, so a face has one number in every placement.
fn find_in(_: &Brep, i: usize) -> usize {
    i
}

/// Corners can come in another order.
fn nearest(corners: &[V3], at: V3) -> Option<usize> {
    (0..corners.len()).min_by(|a, b| corners[*a].dist(at).total_cmp(&corners[*b].dist(at)))
}

fn native(site: &Site) -> Site {
    Site { path: no_path(), ..site.clone() }
}

/// Faces that carry on smoothly from one, the face itself left out.
pub(crate) fn smooth_neighbours(brep: &Brep, face: usize) -> Vec<usize> {
    let mut out = vec![face];
    let mut i = 0;
    while i < out.len() {
        let here = out[i] as u32;
        for edge in brep.edges.iter().filter(|e| e.faces.contains(&here)) {
            let p = edge.middle();
            let [a, b] = edge.faces.map(|f| brep.normal(f as usize, p));
            if a.dist(b) < 1e-4 {
                for f in edge.faces.map(|f| f as usize) {
                    if !out.contains(&f) {
                        out.push(f);
                    }
                }
            }
        }
        i += 1;
    }
    out.remove(0);
    out
}

/// An edge's curve as the API describes it.
pub(crate) fn curve_of(brep: &Brep, i: usize) -> Got<Curve3> {
    let edge = &brep.edges[i];
    let spline = || {
        let curve = brep.spline(i).map_err(|e| crate::failure(e.into()))?;
        Ok(Curve3::Spline { curve: Arc::new(curve), closed: edge.closed(), periodic: false })
    };
    Ok(match &edge.curve {
        EdgeCurve::Line => Curve3::Line { a: edge.points[0], b: edge.points[edge.points.len() - 1] },
        EdgeCurve::Circle { .. } | EdgeCurve::Ellipse { .. } if edge.inside => spline()?,
        EdgeCurve::Circle { frame, r, .. } if edge.closed() => Curve3::Circle { frame: *frame, r: *r },
        EdgeCurve::Circle { frame, r, start, sweep } => {
            Curve3::Arc { frame: *frame, r: *r, start: *start, sweep: *sweep }
        }
        EdgeCurve::Ellipse { frame, major, minor, .. } if edge.closed() => {
            Curve3::Ellipse { frame: *frame, major: *major, minor: *minor }
        }
        EdgeCurve::Ellipse { frame, major, minor, start, sweep } => {
            Curve3::EllipseArc { frame: *frame, major: *major, minor: *minor, start: *start, sweep: *sweep }
        }
        EdgeCurve::Free => spline()?,
    })
}

/// A face's surface as the API describes it.
pub(crate) fn surface_of(brep: &Brep, i: usize) -> Obj {
    let surface = brep.surface(i).clone();
    let inside = brep.faces[i].inside;
    let mut radius = 0.0;
    let frame = match surface {
        // A plane's normal points out of the body here; Fusion's may point either way.
        Surface::Plane { .. } => Frame::from_normal(inside, brep.normal(i, inside)),
        Surface::Cylinder { o, axis, .. } | Surface::Torus { o, axis, .. } => Frame::from_normal(o, axis),
        Surface::Cone { o, axis, half } => {
            // Described where the face is, not at the apex.
            let h = (inside - o).dot(axis);
            radius = (h * half.tan()).abs();
            Frame::from_normal(o + axis * h, axis)
        }
        Surface::Sphere { o, .. } => Frame { o, ..Frame::WORLD },
        Surface::Free(_) => Frame::WORLD,
    };
    Obj::Surface { surface, frame, radius }
}
