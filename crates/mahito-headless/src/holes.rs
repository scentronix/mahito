//! Where a hole is that no sketch has a point for.

use mahito_model::doc::{Away, Held, Hole, Part, Placed, Position, Spots, What};
use mahito_model::units::Kind;
use mahito_script::Value;

use crate::{Args, Got, Obj, State, failure, needs_fusion};

impl State {
    /// What the methods of a `HoleFeatureInput` for that say, without the one for points of a sketch.
    pub(crate) fn hole_place(&mut self, method: &str, args: &Args, c: &str) -> Got<Placed> {
        let on = self.plane_arg(args, 0, c)?;
        let by = match method {
            "setPositionByPoint" => Position::Point(self.point_on(args, 1, c)?),
            "setPositionByPlaneAndOffsets" => Position::Edges {
                hint: self.point_on(args, 1, c)?,
                one: Away { edge: self.hole_edge(args, 2, c)?, distance: self.quantity(args, 3, Kind::Length)? },
                two: match args.get(4) {
                    None | Some(Value::Null) => None,
                    Some(_) => Some(Box::new(Away {
                        edge: self.hole_edge(args, 4, c)?,
                        distance: self.quantity(args, 5, Kind::Length)?,
                    })),
                },
            },
            "setPositionAtCenter" => Position::Centre(self.hole_edge(args, 1, c)?),
            _ => {
                let edge = self.hole_edge(args, 1, c)?;
                let part = match args.index(2)? {
                    0 => Part::Start,
                    1 => Part::Middle,
                    2 => Part::End,
                    _ => return Err(args.wrong(2, "one of adsk.fusion.HoleEdgePositions")),
                };
                let alike = part == Part::Middle || self.model.begins_alike(c, &edge).map_err(failure)?;
                Position::Edge { edge, part: if alike { part } else { part.other() } }
            }
        };
        Ok(Placed { on, by })
    }

    /// A point of the component itself, as in Fusion, also where the face is given in an occurrence.
    fn point_on(&mut self, args: &Args, i: usize, c: &str) -> Got<Held> {
        let wanted = "a Point3D or a vertex";
        let at = match self.obj(args, i, wanted)? {
            Obj::Point(at) => at,
            Obj::Vertex(site, v) if self.home(&site.body) == c => {
                let (site, v) = self.current_vertex(&site, v)?;
                self.frame_at(&site.path).inverse().point(site.brep.vertices[v])
            }
            Obj::Vertex(..) => return Err(needs_fusion("Building on something that belongs to another component")),
            _ => return Err(args.wrong(i, wanted)),
        };
        Ok(Held::new(at.array()))
    }

    fn hole_edge(&mut self, args: &Args, i: usize, c: &str) -> Got<mahito_model::doc::EdgeRef> {
        match self.obj(args, i, "an edge")? {
            Obj::Edge(site, e) if self.home(&site.body) == c => {
                let (site, e) = self.current_edge(&site, e)?;
                Ok(self.edge_of(&site, e))
            }
            Obj::Edge(..) => Err(needs_fusion("Building on something that belongs to another component")),
            _ => Err(args.wrong(i, "an edge")),
        }
    }

    fn hole_spots(&self, id: &str) -> Option<&Spots> {
        let What::Hole(Hole { spots, .. }) = &self.model.doc.feature(id)?.what else { return None };
        Some(spots)
    }

    pub(crate) fn hole_place_class(&self, id: &str) -> &'static str {
        match self.hole_spots(id) {
            Some(Spots::Placed(placed)) => match placed.by {
                Position::Point(_) => "fusion.PointHolePositionDefinition",
                Position::Edges { .. } => "fusion.PlaneAndOffsetsHolePositionDefinition",
                Position::Centre(_) => "fusion.AtCenterHolePositionDefinition",
                Position::Edge { .. } => "fusion.OnEdgeHolePositionDefinition",
            },
            _ => "fusion.SketchPointsHolePositionDefinition",
        }
    }

    pub(crate) fn get_hole_place(&mut self, id: &str, prop: &str) -> Got<Option<Value>> {
        let c = self.component_of(id);
        let Some(spots) = self.hole_spots(id).cloned() else { return Ok(None) };
        let Placed { on, by } = match spots {
            Spots::Sketch { sketch, points } => {
                let points = points.into_iter().map(|p| Obj::SketchPoint(sketch.clone(), p)).collect();
                return Ok((prop == "sketchPoints").then(|| self.fixed("core.ObjectCollection", points)));
            }
            Spots::Placed(placed) => *placed,
        };
        let found = match (prop, &by) {
            ("planarEntity", _) => self.plane_obj(&on, &c),
            ("point", Position::Point(held)) => Some(Obj::Point(held.at.into())),
            ("edgeOne", Position::Edges { one, .. }) => self.edge_obj(&one.edge, &c),
            ("offsetOne", Position::Edges { one, .. }) => return Ok(Some(self.parameter(&one.distance))),
            // Fusion fails at these when there is no second.
            ("edgeTwo", Position::Edges { two, .. }) => two.as_ref().and_then(|two| self.edge_obj(&two.edge, &c)),
            ("offsetTwo", Position::Edges { two, .. }) => {
                let two = two.as_ref().map(|two| self.parameter(&two.distance));
                return Ok(Some(two.unwrap_or(Value::Null)));
            }
            ("centerEdge", Position::Centre(edge)) | ("edge", Position::Edge { edge, .. }) => self.edge_obj(edge, &c),
            ("position", Position::Edge { part, .. }) => return Ok(Some(f64::from(*part as u8).into())),
            _ => return Ok(None),
        };
        Ok(Some(found.map_or(Value::Null, |obj| self.put(obj))))
    }
}
