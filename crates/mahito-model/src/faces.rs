//! Bodies as plain numbers: vertices, edges and faces, in centimetres and radians. `ma push` builds a body
//! from them in Fusion, and `ma pull` tells one so.

use std::f64::consts::{PI, TAU};

use mahito_kernel::trim::{Outline, Patch, Path, Rim};
use mahito_kernel::{Brep, Edge, EdgeCurve, Frame, NurbsCurve, Surface, V3};
use serde::Deserialize;
use serde_json::{Value as Json, json};

use crate::eval::ModelError;

type Result<T> = std::result::Result<T, ModelError>;

/// Fusion drops the faces of a body as thin as this, and says nothing.
const THIN: f64 = 1e-6;

fn curve(brep: &Brep, e: usize) -> Result<Json> {
    let edge = &brep.edges[e];
    // Told from where it starts, so that no angle is below zero.
    let from = |frame: &Frame, start: f64| (frame.x * start.cos() + frame.y * start.sin()).array();
    Ok(match &edge.curve {
        EdgeCurve::Line => json!({ "type": "line" }),
        EdgeCurve::Circle { frame, r, .. } if edge.closed() => {
            json!({ "type": "circle", "o": frame.o.array(), "n": frame.z.array(), "r": r })
        }
        EdgeCurve::Circle { frame, r, start, sweep } => json!({
            "type": "arc", "o": frame.o.array(), "n": frame.z.array(), "x": from(frame, *start), "r": r,
            "start": 0.0, "end": sweep,
        }),
        EdgeCurve::Ellipse { frame, major, minor, start, sweep } => {
            let mut out = json!({
                "type": "ellipse", "o": frame.o.array(), "n": frame.z.array(), "x": frame.x.array(),
                "major": major, "minor": minor,
            });
            if !edge.closed() {
                // The longer axis points both ways: from one of them the angles are the smaller.
                let start = start.rem_euclid(TAU);
                let turned = start >= PI;
                let start = if turned { start - PI } else { start };
                let x = if turned { -frame.x } else { frame.x };
                out["type"] = json!("ellipticArc");
                out["x"] = json!(x.array());
                (out["start"], out["end"]) = (json!(start), json!(start + sweep));
            }
            out
        }
        EdgeCurve::Free => {
            let curve = brep.spline(e)?;
            let points: Vec<[f64; 3]> = curve.points.into_iter().map(V3::array).collect();
            json!({ "type": "nurbs", "degree": curve.degree, "points": points, "knots": curve.knots })
        }
    })
}

/// The surface of a face, and whether its own normal points into the body.
fn surface(brep: &Brep, f: usize) -> Result<(Json, bool)> {
    let face = &brep.faces[f];
    let (own, out) = (brep.surface(f), brep.normal(f, face.inside));
    let reversed = own.normal(face.inside).dot(out) < 0.0;
    Ok(match *own {
        Surface::Free(_) => {
            return Err(ModelError::needs_fusion("Telling a body with a free-form face by its faces"));
        }
        Surface::Plane { .. } => (json!({ "type": "plane", "o": face.inside.array(), "n": out.array() }), false),
        Surface::Cylinder { o, axis, r } => {
            (json!({ "type": "cylinder", "o": o.array(), "axis": axis.array(), "r": r }), reversed)
        }
        Surface::Cone { o, axis, half } => {
            // Told where the face is: at its tip a cone has no radius to give.
            let h = (face.inside - o).dot(axis);
            let (o, r) = ((o + axis * h).array(), h * half.tan());
            (json!({ "type": "cone", "o": o, "axis": axis.array(), "r": r, "half": half }), reversed)
        }
        Surface::Sphere { o, r } => (json!({ "type": "sphere", "o": o.array(), "r": r }), reversed),
        Surface::Torus { major, minor, .. } if face.loops.is_empty() && minor >= major => {
            return Err(ModelError::new(
                "NEEDS_FUSION",
                "A ring that goes through its own middle cannot be given to Fusion.",
            ));
        }
        Surface::Torus { o, axis, major, minor } => {
            (json!({ "type": "torus", "o": o.array(), "axis": axis.array(), "major": major, "minor": minor }), reversed)
        }
    })
}

/// A body for `push` to build, with what it has to come out as: Fusion makes a solid of much that is wrong
/// as well.
pub fn told(brep: &Brep) -> Result<Json> {
    let size = brep.bounds.max - brep.bounds.min;
    if size.x.min(size.y).min(size.z) < THIN {
        return Err(ModelError::new("NEEDS_FUSION", "A body thinner than 0.00001 mm cannot be given to Fusion."));
    }
    let edge = |(i, e): (usize, &Edge)| -> Result<Json> {
        Ok(json!({ "curve": curve(brep, i)?, "from": e.vertices[0], "to": e.vertices[1] }))
    };
    let edges: Vec<Json> = brep.edges.iter().enumerate().map(edge).collect::<Result<_>>()?;
    let mut tips = 0;
    let mut shells = Vec::new();
    for shell in brep.shells() {
        let mut faces = Vec::new();
        for f in shell {
            let face = &brep.faces[f as usize];
            let (surface, reversed) = surface(brep, f as usize)?;
            if let Surface::Cone { o, .. } = brep.surface(f as usize) {
                // Fusion puts an edge without a length at the tip of a cone, unless one ends there already.
                let mut corners =
                    face.facets.iter().flat_map(|i| brep.solid.facets[*i as usize].loops.iter().flatten());
                let mut ends = face.loops.iter().flatten().flat_map(|(e, _)| brep.edges[*e as usize].vertices);
                let at = |p: V3| p.dist(*o) < THIN;
                let ended = ends.any(|v| at(brep.vertices[v as usize]));
                tips += usize::from(!ended && corners.any(|p| at(brep.solid.points[*p as usize])));
            }
            let ring = |ring: &Vec<(u32, bool)>| ring.iter().map(|(e, along)| json!([e, !along])).collect::<Vec<_>>();
            let loops: Vec<_> = face.loops.iter().map(ring).collect();
            faces.push(json!({ "surface": surface, "reversed": reversed, "loops": loops }));
        }
        shells.push(json!({ "faces": faces }));
    }
    Ok(json!({
        "vertices": brep.vertices.iter().map(|v| v.array()).collect::<Vec<_>>(),
        "edges": edges,
        "lumps": [shells],
        "volume": brep.volume, "area": brep.area, "centre": brep.centre.array(),
        "counts": { "faces": brep.faces.len(), "edges": edges.len() + tips },
    }))
}

type P = [f64; 3];

#[derive(Deserialize)]
struct Told {
    vertices: Vec<P>,
    edges: Vec<ToldEdge>,
    lumps: Vec<Vec<ToldShell>>,
}

#[derive(Deserialize)]
struct ToldEdge {
    curve: ToldCurve,
    from: u32,
    to: u32,
    /// A point somewhere between its ends.
    #[serde(default)]
    middle: Option<P>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ToldCurve {
    Line,
    #[serde(alias = "arc")]
    Circle {
        o: P,
        n: P,
        r: f64,
    },
    #[serde(alias = "ellipticArc")]
    Ellipse {
        o: P,
        n: P,
        x: P,
        major: f64,
        minor: f64,
    },
    Nurbs {
        degree: usize,
        points: Vec<P>,
        knots: Vec<f64>,
        #[serde(default)]
        weights: Vec<f64>,
    },
}

#[derive(Deserialize)]
struct ToldShell {
    faces: Vec<ToldFace>,
}

#[derive(Deserialize)]
struct ToldFace {
    surface: ToldSurface,
    reversed: bool,
    /// Edges, each with whether it is walked against its own way.
    loops: Vec<Vec<(u32, bool)>>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ToldSurface {
    Plane { o: P, n: P },
    Cylinder { o: P, axis: P, r: f64 },
    Cone { o: P, axis: P, r: f64, half: f64 },
    Sphere { o: P, r: f64 },
    Torus { o: P, axis: P, major: f64, minor: f64 },
}

/// Reads a body told in the same numbers.
pub fn read(body: &Json) -> Result<Outline> {
    let bad = |what: String| ModelError::new("BAD_OUTLINE", format!("A body cannot be read: {what}."));
    let Told { vertices, edges, lumps } = Told::deserialize(body).map_err(|e| bad(e.to_string()))?;
    let vertices: Vec<V3> = vertices.into_iter().map(V3::from).collect();
    let known = |n: u32, list: usize| if (n as usize) < list { Ok(n) } else { Err(bad(format!("there is no {n}"))) };
    let [shells] = &lumps[..] else { return Err(bad(format!("it is in {} pieces", lumps.len()))) };
    let mut rims = Vec::new();
    for ToldEdge { curve, from, to, middle } in edges {
        let ends = [known(from, vertices.len())?, known(to, vertices.len())?];
        let mut along = true;
        let path = match curve {
            ToldCurve::Line => Path::Line,
            ToldCurve::Circle { o, n, r } => {
                Path::Ellipse { frame: Frame::from_normal(o.into(), n.into()), major: r, minor: r }
            }
            ToldCurve::Ellipse { o, n, x, major, minor } => {
                Path::Ellipse { frame: Frame::new(o.into(), n.into(), x.into()), major, minor }
            }
            ToldCurve::Nurbs { degree, points, knots, weights } => {
                let weights = weights.into_iter().chain(std::iter::repeat(1.0)).take(points.len()).collect();
                let curve = NurbsCurve::new(degree, knots, points.into_iter().map(V3::from).collect(), weights);
                Path::Spline(curve.map_err(|e| bad(e.to_string()))?)
            }
        };
        // Whether it runs the way its curve does is told by a point it goes through.
        if let (Path::Ellipse { frame, major, minor }, Some(middle), true) = (&path, middle.map(V3::from), from != to) {
            let angle = |p: V3| {
                let q = frame.local(p);
                (q.y / minor).atan2(q.x / major)
            };
            let start = angle(vertices[from as usize]);
            let after = |p: V3| (angle(p) - start).rem_euclid(TAU);
            along = after(middle) <= after(vertices[to as usize]);
        }
        rims.push(Rim { path, ends, along });
    }
    let mut patches = Vec::new();
    for (shell, ToldShell { faces }) in shells.iter().enumerate() {
        for ToldFace { surface, reversed, loops } in faces {
            let unit = |d: P| V3::from(d).unit();
            let surface = match *surface {
                ToldSurface::Plane { o, n } => Surface::Plane { o: o.into(), n: unit(n) },
                ToldSurface::Cylinder { o, axis, r } => Surface::Cylinder { o: o.into(), axis: unit(axis), r },
                ToldSurface::Cone { o, axis, r, half } => {
                    let axis = unit(axis) * half.signum();
                    Surface::Cone { o: V3::from(o) - axis * (r / half.abs().tan()), axis, half: half.abs() }
                }
                ToldSurface::Sphere { o, r } => Surface::Sphere { o: o.into(), r },
                ToldSurface::Torus { o, axis, major, minor } => {
                    Surface::Torus { o: o.into(), axis: unit(axis), major, minor }
                }
            };
            let mut rings = Vec::new();
            for ring in loops {
                let ring = ring.iter().map(|(e, against)| Ok((known(*e, rims.len())?, !against)));
                rings.push(ring.collect::<Result<Vec<_>>>()?);
            }
            patches.push(Patch { surface, flip: *reversed, loops: rings, shell: shell as u32 });
        }
    }
    Ok(Outline { points: vertices, rims, patches })
}
