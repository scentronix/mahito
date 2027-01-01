//! Surface features as Fusion's API has them, besides the extrusions and revolves that make surfaces.

use mahito_model::Cell;
use mahito_model::doc::{PathRef, PlaneRef, What};
use mahito_model::surfacing::{Extend, Going, Part, Patch, Surfacing, Tool, Trim};
use mahito_model::units::Kind;
use mahito_script::{Failure, Value};

use crate::brep::no_path;
use crate::features::Input;
use crate::{Args, Got, Obj, Site, State, failure, needs_fusion};

const GOING: [Going; 3] = [Going::Natural, Going::Tangent, Going::Perpendicular];

/// What a patch is given to fill.
enum Boundary {
    Profiles(Vec<mahito_model::doc::ProfileRef>),
    Curves(Vec<PathRef>),
}

/// The other free edges of a body that follow on one, all the way round. None if they part on the way.
fn rim(site: &Site, first: usize) -> Option<Vec<usize>> {
    let edges = &site.brep.edges;
    edges[first].rim?;
    let mut out = vec![first];
    let [start, mut at] = edges[first].vertices;
    while at != start {
        let last = out[out.len() - 1];
        let on = |e: &usize| *e != last && edges[*e].rim.is_some() && edges[*e].vertices.contains(&at);
        let next: Vec<usize> = (0..edges.len()).filter(on).collect();
        let [next] = next[..] else { return None };
        let [a, b] = edges[next].vertices;
        at = if a == at { b } else { a };
        out.push(next);
    }
    Some(out)
}

impl State {
    fn boundary(&mut self, args: &Args, i: usize, c: &str) -> Got<Boundary> {
        let wanted = "a Profile, a closed Path, or sketch curves and edges that close";
        let objs = self.objs(args, i, wanted)?;
        if let [Obj::Profile(..), ..] = objs[..] {
            return self.profile_refs(args, i, c).map(Boundary::Profiles);
        }
        let several = |o: &mahito_script::Object| matches!(self.at(o.handle), Ok(Obj::Group(_) | Obj::List(_)));
        let single = matches!(args.get(i), Some(Value::Object(o)) if !several(o));
        let mut out: Vec<PathRef> = Vec::new();
        for obj in objs {
            match obj {
                Obj::SketchCurve(s, id) if self.component_of(&s) == c => {
                    let ids = if single { self.chained(&s, &id)? } else { vec![id.clone()] };
                    // The one that was picked comes first: it says which way round they go.
                    let at = ids.iter().position(|other| *other == id).unwrap_or(0);
                    let ids = ids[at..].iter().chain(&ids[..at]);
                    out.extend(ids.map(|id| PathRef::Curve([s.clone(), id.clone()])));
                }
                Obj::Edge(site, e) if self.home(&site.body) == c => {
                    let (site, e) = self.current_edge(&site, e)?;
                    let round = if single {
                        rim(&site, e).ok_or_else(|| {
                            args.wrong(i, "an edge with one face, or an ObjectCollection of edges that close")
                        })?
                    } else {
                        vec![e]
                    };
                    out.extend(round.into_iter().map(|e| PathRef::Edge(self.edge_of(&site, e))));
                }
                Obj::SweepPath(component, path, _) if component == c => out.extend(path.iter().cloned()),
                Obj::SketchCurve(..) | Obj::Edge(..) | Obj::SweepPath(..) => {
                    return Err(needs_fusion("A patch round curves of another component"));
                }
                _ => return Err(args.wrong(i, wanted)),
            }
        }
        if out.is_empty() {
            return Err(args.wrong(i, wanted));
        }
        // Picked alone, a curve says which side is out. Of several that were drawn both ways it is none of them.
        if !single && self.model.goes_round(c, &out).is_ok_and(|all| !all) {
            return Err(needs_fusion("A patch round several curves that were not all drawn the same way round").hint(
                "Give it one of them: it finds the others, and looks to where that one goes round to the left.",
            ));
        }
        Ok(Boundary::Curves(out))
    }

    fn trim_tool(&mut self, args: &Args, c: &str) -> Got<Tool> {
        let wanted = "a surface body, a face, a construction plane or a sketch curve of the same component";
        Ok(match self.obj(args, 0, wanted)? {
            Obj::Body(_, id) if self.home(&id) == c => Tool::Body(id.to_string()),
            Obj::SketchCurve(s, id) if self.component_of(&s) == c => {
                Tool::Curves(self.chained(&s, &id)?.into_iter().map(|id| PathRef::Curve([s.clone(), id])).collect())
            }
            Obj::Face(site, f) if self.home(&site.body) == c => {
                let (site, f) = self.current_face(&site, f)?;
                Tool::Face(self.face_of(&site, f))
            }
            obj @ (Obj::Plane(_) | Obj::OriginPlane(..)) => match self.plane_ref(&obj, c) {
                Some(Ok(PlaneRef::Origin(name))) => Tool::Origin(name),
                Some(Ok(PlaneRef::Feature(id))) => Tool::Plane(id),
                _ => return Err(args.wrong(0, wanted)),
            },
            _ => return Err(args.wrong(0, wanted)),
        })
    }

    fn going(args: &Args, i: usize) -> Got<Going> {
        let wanted = "one of adsk.fusion.SurfaceExtendTypes";
        GOING.get(args.index(i)?).copied().ok_or_else(|| args.wrong(i, wanted))
    }

    /// Fills in what `createInput` of these collections was given.
    pub(crate) fn begin_surfacing(&mut self, input: &mut Input, args: &Args) -> Got<()> {
        let c = input.component.clone();
        let given = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
        let mut keep = |prop: &str, value: Value| {
            input.given.insert(prop.to_owned(), value);
        };
        match input.class {
            "fusion.PatchFeatureInput" => {
                self.boundary(args, 0, &c)?;
                if self.operation(args, 1)? != mahito_model::doc::Operation::New {
                    return Err(args.wrong(1, "NewBodyFeatureOperation: a patch is always a body of its own"));
                }
                keep("boundaryCurve", given(0));
                keep("operation", given(1));
            }
            "fusion.TrimFeatureInput" => {
                let elsewhere = self.model.bodies().iter().any(|b| b.component != c && b.solid.open.is_some());
                if elsewhere {
                    return Err(needs_fusion(
                        "Trimming while another component has a surface body, which Fusion cuts too,",
                    ));
                }
                let tool = self.trim_tool(args, &c)?;
                keep("trimTool", given(0));
                let cells = self.model.cells(&c, &tool).map_err(failure)?;
                input.cells = cells.into_iter().map(|cell| (cell, false)).collect();
            }
            _ => {
                self.edge_refs(args, 0, &c)?;
                self.quantity(args, 1, Kind::Length)?;
                Self::going(args, 2)?;
                keep("edges", given(0));
                keep("distance", given(1));
                keep("extendType", given(2));
                keep("isChainingEnabled", args.flag(3, true).into());
                keep("extendAlignment", 0.0.into());
            }
        }
        Ok(())
    }

    /// Whether a property of these can be set to this.
    pub(crate) fn check_surfacing(&mut self, input: &Input, prop: &str, args: &Args) -> Got<()> {
        let c = input.component.clone();
        match (input.class, prop) {
            ("fusion.PatchFeatureInput", "boundaryCurve") => drop(self.boundary(args, 0, &c)?),
            ("fusion.PatchFeatureInput", "groupContinuity") if args.index(0)? > 0 => {
                return Err(needs_fusion("A patch that goes on smoothly from the faces round it"));
            }
            ("fusion.ExtendFeatureInput", "edges") => drop(self.edge_refs(args, 0, &c)?),
            ("fusion.ExtendFeatureInput", "distance") => drop(self.quantity(args, 0, Kind::Length)?),
            ("fusion.ExtendFeatureInput", "extendType") => drop(Self::going(args, 0)?),
            ("fusion.ExtendFeatureInput", "extendAlignment") if args.index(0)? > 1 => {
                return Err(args.wrong(0, "one of adsk.fusion.SurfaceExtendAlignment"));
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn build_surfacing(&mut self, input: &Input) -> Got<What> {
        let c = input.component.clone();
        Ok(What::Surfacing(match input.class {
            "fusion.PatchFeatureInput" => {
                let (mut profiles, mut around) = (Vec::new(), Vec::new());
                match input.read("boundaryCurve", |a| self.boundary(a, 0, &c))? {
                    Boundary::Profiles(list) => profiles = list,
                    Boundary::Curves(list) => around = list,
                }
                Surfacing::Patch(Patch { profiles, around, looks: None })
            }
            "fusion.TrimFeatureInput" => Surfacing::Trim(Trim {
                tool: input.read("trimTool", |a| self.trim_tool(a, &c))?,
                gone: input.cells.iter().filter(|(_, gone)| *gone).map(|(cell, _)| cell.part.clone()).collect(),
            }),
            _ => Surfacing::Extend(Extend {
                edges: input.read("edges", |a| self.edge_refs(a, 0, &c))?,
                distance: input.read("distance", |a| self.quantity(a, 0, Kind::Length))?,
                going: input.read("extendType", |a| Self::going(a, 0))?,
                aligned: input.read("extendAlignment", |a| a.index(0))? == 1,
                chain: input.read("isChainingEnabled", |a| Ok(a.flag(0, true)))?,
            }),
        }))
    }

    /// What is only on these inputs.
    pub(crate) fn get_surfacing_given(&mut self, handle: u32, input: &Input, prop: &str) -> Option<Value> {
        Some(match (input.class, prop) {
            ("fusion.TrimFeatureInput", "bRepCells") => {
                let cells = (0..input.cells.len()).map(|i| Obj::Cell(handle, i)).collect();
                self.fixed("fusion.BRepCells", cells)
            }
            ("fusion.PatchFeatureInput", "groupContinuity") => {
                input.given.get(prop).cloned().unwrap_or(Value::Num(0.0))
            }
            ("fusion.PatchFeatureInput", "isGroupEdges") => input.given.get(prop).cloned().unwrap_or(true.into()),
            _ => return None,
        })
    }

    fn cell(&self, obj: &Obj) -> Got<(Cell, bool)> {
        let gone = || Failure::new("LOST_REFERENCE", "The cell is no longer there.");
        match obj {
            Obj::MadeCell(made) => Ok((**made).clone()),
            Obj::Cell(input, i) => match self.at(*input)? {
                Obj::Input(input) => input.cells.get(*i).cloned().ok_or_else(gone),
                _ => Err(gone()),
            },
            _ => Err(gone()),
        }
    }

    pub(crate) fn get_cell(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        let (cell, gone) = self.cell(obj)?;
        let made = match prop {
            "isSelected" => return Ok(Some(gone.into())),
            "cellBody" => Obj::Loose(cell.brep.clone()),
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    pub(crate) fn set_cell(&mut self, input: u32, i: usize, prop: &str, args: &Args) -> Got<bool> {
        self.cell(&Obj::Cell(input, i))?;
        if prop != "isSelected" {
            return Ok(false);
        }
        if let Some(Obj::Input(input)) = self.objects.get_mut(input as usize)
            && let Some((_, gone)) = input.cells.get_mut(i)
        {
            *gone = args.flag(0, true);
        }
        Ok(true)
    }

    pub(crate) fn get_surfacing(&mut self, id: &str, s: &Surfacing, prop: &str) -> Got<Option<Value>> {
        let component = self.component_of(id);
        if matches!(prop, "boundaryCurve" | "trimTool" | "bRepCells" | "edges")
            && self.model.doc.position(id).is_some_and(|at| at < self.model.marker())
        {
            return Err(Failure::new("FUSION_ERROR", format!("`{prop}` is told only right before the feature."))
                .hint("`feature.timelineObject.rollTo(true)` goes there."));
        }
        Ok(match (s, prop) {
            (Surfacing::Patch(p), "boundaryCurve") if !p.profiles.is_empty() => Some(self.profile_obj(&p.profiles)?),
            (Surfacing::Patch(p), "boundaryCurve") => {
                let curve = |state: &mut State, r: &PathRef| match r {
                    PathRef::Curve([s, id]) => Some(Obj::SketchCurve(s.clone(), id.clone())),
                    PathRef::Edge(edge) => state.edge_obj(edge, &component),
                };
                let curves = p.around.iter().filter_map(|r| curve(self, r)).collect();
                Some(self.fixed("core.ObjectCollection", curves))
            }
            (Surfacing::Patch(_), "operation") => Some(3.0.into()),
            (Surfacing::Trim(t), "trimTool") => {
                let tool = match &t.tool {
                    Tool::Origin(name) => self.plane_obj(&PlaneRef::Origin(name.clone()), &component),
                    Tool::Plane(id) => Some(Obj::Plane(id.clone())),
                    Tool::Curves(refs) => refs.first().and_then(|r| match r {
                        PathRef::Curve([s, id]) => Some(Obj::SketchCurve(s.clone(), id.clone())),
                        PathRef::Edge(_) => None,
                    }),
                    Tool::Face(face) => self.face_obj(face, &component),
                    Tool::Body(id) => self.model.body(id).map(|b| Obj::Body(no_path(), b.id.as_str().into())),
                };
                Some(tool.map_or(Value::Null, |tool| self.put(tool)))
            }
            (Surfacing::Trim(t), "bRepCells") => {
                let mut left = t.gone.clone();
                let mut cells = Vec::new();
                for cell in self.model.cells(&component, &t.tool).map_err(failure)? {
                    let near = |part: &Part| {
                        let d = (0..3).map(|i| (part.near[i] - cell.part.near[i]).powi(2)).sum::<f64>();
                        part.of == cell.part.of && part.inside == cell.part.inside && d < 1e-12
                    };
                    let gone = left.iter().position(near).map(|i| left.swap_remove(i)).is_some();
                    cells.push(Obj::MadeCell(Box::new((cell, gone))));
                }
                Some(self.fixed("fusion.BRepCells", cells))
            }
            (Surfacing::Extend(e), "edges") => {
                let edges = e.edges.iter().filter_map(|r| self.edge_obj(r, &component)).collect();
                Some(self.fixed("core.ObjectCollection", edges))
            }
            (Surfacing::Extend(e), "distance") => Some(self.parameter(&e.distance)),
            (Surfacing::Extend(e), "extendType") => {
                Some((GOING.iter().position(|g| *g == e.going).unwrap_or(0) as f64).into())
            }
            (Surfacing::Extend(e), "extendAlignment") => Some(f64::from(u8::from(e.aligned)).into()),
            _ => None,
        })
    }
}
