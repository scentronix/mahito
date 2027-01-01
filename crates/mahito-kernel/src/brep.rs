//! The exact boundary of a solid: faces, edges and vertices with their true geometry, and what
//! they measure.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;
use std::sync::OnceLock;

use crate::boolean::ring;
use crate::clearance::Extent;
use crate::math::{Frame, V2, V3, WELD, off_segment, v2, v3};
use crate::near::touch;
use crate::nurbs::{Nurbs, NurbsCurve, SIDES, Side};
use crate::solid::{Bounds, Face, Facet, FxMap, KernelError, Pool, Result, Sets, Solid, edge_key, edges_of, with_room};
use crate::surface::{Flat, Place, Surface, circles_shared, places, settle, settle_near};

#[derive(Clone, Debug, PartialEq)]
pub enum EdgeCurve {
    Line,
    /// `frame.z` is the axis; the edge runs counter-clockwise from `start` by `sweep`.
    Circle {
        frame: Frame,
        r: f64,
        start: f64,
        sweep: f64,
    },
    /// `frame.x` is the direction of the longer half axis.
    Ellipse {
        frame: Frame,
        major: f64,
        minor: f64,
        start: f64,
        sweep: f64,
    },
    /// No simpler description: the points say where it runs.
    Free,
}

#[derive(Clone, Debug)]
pub struct Edge {
    /// The faces on the left and the right of the edge, seen from outside.
    pub faces: [u32; 2],
    pub curve: EdgeCurve,
    /// Points along it, exact: a closed edge ends with its first point again.
    pub points: Vec<V3>,
    /// The vertices it runs between, the same one twice when closed.
    pub vertices: [u32; 2],
    pub length: f64,
    /// Whether it was cut inside a free-form face. Fusion calls that a free-form curve, also where it is
    /// as good as a circle.
    pub inside: bool,
}

impl Edge {
    pub fn closed(&self) -> bool {
        self.vertices[0] == self.vertices[1]
    }

    /// The direction of a line, and of the axis an arc turns about.
    pub fn heads(&self) -> V3 {
        match &self.curve {
            EdgeCurve::Line => self.points[self.points.len() - 1] - self.points[0],
            EdgeCurve::Circle { frame, .. } | EdgeCurve::Ellipse { frame, .. } => frame.z,
            EdgeCurve::Free => V3::ZERO,
        }
    }

    fn reversed(self) -> Edge {
        let back = |frame: Frame| Frame { y: -frame.y, z: -frame.z, ..frame };
        Edge {
            faces: [self.faces[1], self.faces[0]],
            vertices: [self.vertices[1], self.vertices[0]],
            points: self.points.into_iter().rev().collect(),
            curve: match self.curve {
                EdgeCurve::Circle { frame, r, start, sweep } => {
                    EdgeCurve::Circle { frame: back(frame), r, start: -start - sweep, sweep }
                }
                EdgeCurve::Ellipse { frame, major, minor, start, sweep } => {
                    EdgeCurve::Ellipse { frame: back(frame), major, minor, start: -start - sweep, sweep }
                }
                same => same,
            },
            length: self.length,
            inside: self.inside,
        }
    }

    /// Which way the edge runs at its middle.
    pub fn heading(&self) -> V3 {
        let middle = self.middle();
        let nearest = self.points.windows(2).min_by(|p, q| {
            let d = |w: &[V3]| w[0].lerp(w[1], 0.5).dist(middle);
            d(p).total_cmp(&d(q))
        });
        nearest.map_or(V3::ZERO, |w| (w[1] - w[0]).unit())
    }

    /// The point half way along, or for a free-form edge the one nearest to that of those it is
    /// exactly known at.
    pub fn middle(&self) -> V3 {
        match &self.curve {
            EdgeCurve::Line => self.points[0].lerp(self.points[self.points.len() - 1], 0.5),
            EdgeCurve::Circle { frame, r, start, sweep } => {
                let a = start + sweep * 0.5;
                frame.point(v3(r * a.cos(), r * a.sin(), 0.0))
            }
            _ => {
                let half = self.length * 0.5;
                let mut run = 0.0;
                let mut best = (half, self.points[0]);
                for w in self.points.windows(2) {
                    run += w[0].dist(w[1]);
                    if (run - half).abs() < best.0 {
                        best = ((run - half).abs(), w[1]);
                    }
                }
                best.1
            }
        }
    }

    /// Where a free-form edge between these surfaces turns back along one of these axes and can leave the box, which is
    /// told along them.
    fn turns(&self, on: &[&Surface; 2], axes: &[V3; 3], within: &Bounds) -> Vec<V3> {
        let mut out = Vec::new();
        let way = |p: V3| on[0].normal(p).cross(on[1].normal(p));
        for w in self.points.windows(2) {
            let (p, q) = (w[0], w[1]);
            for (axis, i) in axes.iter().zip([V3::X, V3::Y, V3::Z]) {
                // Between two points it goes no further out than they are apart.
                let room = |p: V3| (p.dot(*axis) - within.min.dot(i)).min(within.max.dot(i) - p.dot(*axis));
                let (here, there) = (way(p).dot(*axis), way(q).dot(*axis));
                if here * there >= 0.0 || room(p).min(room(q)) > p.dist(q) {
                    continue;
                }
                // Half of what is left goes each time.
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..40 {
                    let half = (low + high) * 0.5;
                    match between(p, q, half, on) {
                        Some(r) if way(r).dot(*axis) * here > 0.0 => low = half,
                        _ => high = half,
                    }
                }
                out.extend(between(p, q, low, on));
            }
        }
        out
    }

    /// How far a point is from the edge. For a free-form edge, from the chords between its points.
    pub fn distance(&self, p: V3) -> f64 {
        if let EdgeCurve::Circle { frame, r, start, sweep } = &self.curve {
            let q = frame.local(p);
            let turn = (q.y.atan2(q.x) - start) * sweep.signum();
            if turn.rem_euclid(std::f64::consts::TAU) <= sweep.abs() {
                return (q.x.hypot(q.y) - r).hypot(q.z);
            }
            return p.dist(self.points[0]).min(p.dist(self.points[self.points.len() - 1]));
        }
        self.points.windows(2).map(|w| off_segment(p, w[0], w[1])).fold(f64::INFINITY, f64::min)
    }

    pub fn kind(&self) -> &'static str {
        match self.curve {
            EdgeCurve::Line => "Line3D",
            _ if self.inside => "NurbsCurve3D",
            EdgeCurve::Circle { .. } if self.closed() => "Circle3D",
            EdgeCurve::Circle { .. } => "Arc3D",
            EdgeCurve::Ellipse { .. } if self.closed() => "Ellipse3D",
            EdgeCurve::Ellipse { .. } => "EllipticalArc3D",
            EdgeCurve::Free => "NurbsCurve3D",
        }
    }
}

#[derive(Clone, Debug)]
pub struct BrepFace {
    /// The solid's face record: several boundary faces can share one, when a cut parted it.
    pub source: u32,
    pub facets: Vec<u32>,
    /// Edge numbers with whether each is walked forwards; the outer loop first.
    pub loops: Vec<Vec<(u32, bool)>>,
    pub area: f64,
    pub centroid: V3,
    /// A point on the face, away from its border.
    pub inside: V3,
}

#[derive(Clone, Debug)]
pub struct Brep {
    /// The solid with every point moved to its exact place.
    pub solid: Solid,
    pub faces: Vec<BrepFace>,
    pub edges: Vec<Edge>,
    pub vertices: Vec<V3>,
    pub volume: f64,
    pub area: f64,
    pub centre: V3,
    pub bounds: Bounds,
}

const NODES: usize = 7;

/// Points along a facet edge and what integrates over them: Chebyshev-Lobatto nodes on [0, 1],
/// their derivative matrix and quadrature weights.
struct Rule {
    t: [f64; NODES],
    d: [[f64; NODES]; NODES],
    w: [f64; NODES],
    /// Gauss-Legendre on [0, 1].
    g: [(f64, f64); 5],
    /// With the values at those, how much of the third and the fourth Legendre polynomial is in them.
    high: [[f64; 5]; 2],
}

fn rule() -> &'static Rule {
    static RULE: OnceLock<Rule> = OnceLock::new();
    RULE.get_or_init(|| {
        let n = NODES - 1;
        let mut t = [0.0; NODES];
        for (i, t) in t.iter_mut().enumerate() {
            *t = 0.5 - 0.5 * (std::f64::consts::PI * i as f64 / n as f64).cos();
        }
        // The derivatives and integrals of the Lagrange polynomials through the nodes.
        let mut d = [[0.0; NODES]; NODES];
        let bary: Vec<f64> =
            (0..NODES).map(|i| 1.0 / (0..NODES).filter(|&k| k != i).map(|k| t[i] - t[k]).product::<f64>()).collect();
        for i in 0..NODES {
            for j in 0..NODES {
                if i != j {
                    d[i][j] = bary[j] / bary[i] / (t[i] - t[j]);
                    d[i][i] -= d[i][j];
                }
            }
        }
        let s = [0.0, 0.538_469_310_105_683_1, 0.906_179_845_938_664];
        let c = [0.568_888_888_888_888_9, 0.478_628_670_499_366_47, 0.236_926_885_056_189_08];
        let g = [(-s[2], c[2]), (-s[1], c[1]), (0.0, c[0]), (s[1], c[1]), (s[2], c[2])]
            .map(|(x, w)| (0.5 + 0.5 * x, 0.5 * w));
        let mut w = [0.0; NODES];
        for (i, w) in w.iter_mut().enumerate() {
            for (x, gw) in g {
                let basis: f64 = (0..NODES).filter(|&k| k != i).map(|k| (x - t[k]) / (t[i] - t[k])).product();
                *w += gw * basis;
            }
        }
        let high = [3, 4].map(|k| {
            g.map(|(x, w)| {
                let x = 2.0 * x - 1.0;
                let p = [x * (5.0 * x * x - 3.0) / 2.0, ((35.0 * x * x - 30.0) * x * x + 3.0) / 8.0][k - 3];
                (2 * k + 1) as f64 * w * p
            })
        });
        Rule { t, d, w, g, high }
    })
}

/// Integrals over a patch of face: area, area × position, volume and volume × position.
#[derive(Clone, Copy, Default)]
struct Sums([f64; 8]);

impl Brep {
    pub fn of(solid: &Solid) -> Brep {
        let (mut brep, face_of) = Brep::traced(solid);
        brep.measure(&face_of);
        brep.bounds = brep.reach(Extent::Whole, [V3::X, V3::Y, V3::Z]);
        brep
    }

    /// An error if its volume, or what else is worked out by halving, did not come to a number, or came to one that
    /// the facets are too close to the surfaces for.
    pub fn check_measures(&self) -> Result<()> {
        let off = (self.volume - self.solid.facet_volume()).abs();
        let room = 2.0 * self.beside_facets() + WELD * self.area;
        if self.area.is_finite() && self.volume > 0.0 && off <= room {
            return Ok(());
        }
        Err(KernelError::Unsupported("A face too uneven to be measured".into()))
    }

    /// How much there is between the facets and the surfaces they are on, and up to a third more.
    fn beside_facets(&self) -> f64 {
        let points = &self.solid.points;
        let one = |facet: &Facet| {
            let surface = &self.solid.faces[facet.face as usize].surface;
            let ring = &facet.loops[0];
            let middle = ring.iter().fold(V3::ZERO, |sum, &v| sum + points[v as usize]) * (1.0 / ring.len() as f64);
            let gap = match surface.free() {
                Some(s) => facet.flat.dist(s.at(facet.at.x, facet.at.y).p),
                None => surface.dist(middle),
            };
            let base = points[ring[0] as usize];
            let across = edges_of(&facet.loops)
                .fold(V3::ZERO, |sum, (a, b)| sum + (points[a as usize] - base).cross(points[b as usize] - base));
            across.len() * 0.5 * gap.abs()
        };
        self.solid.facets.iter().map(one).sum()
    }

    /// The boundary without what it measures, which takes most of the time. With the face of every facet.
    pub(crate) fn traced(solid: &Solid) -> (Brep, Vec<u32>) {
        let solid = settled(solid);
        let seams = seams(&solid);
        let (face_of, count) = connected_faces(&solid, &seams);
        let mut faces: Vec<BrepFace> = (0..count)
            .map(|_| BrepFace {
                source: 0,
                facets: Vec::new(),
                loops: Vec::new(),
                area: 0.0,
                centroid: V3::ZERO,
                inside: V3::ZERO,
            })
            .collect();
        for (i, &f) in face_of.iter().enumerate() {
            faces[f as usize].source = solid.facets[i].face;
            faces[f as usize].facets.push(i as u32);
        }

        let (edges, vertices, parts) = trace_edges(&solid, &face_of, &faces, &seams);
        let mut brep =
            Brep { faces, edges, vertices, volume: 0.0, area: 0.0, centre: V3::ZERO, bounds: Bounds::EMPTY, solid };
        brep.trace_loops();
        brep.trace_seamed(&face_of, &parts);
        (brep, face_of)
    }

    pub fn surface(&self, face: usize) -> &Surface {
        &self.solid.faces[self.faces[face].source as usize].surface
    }

    pub fn label(&self, face: usize) -> &crate::solid::Label {
        &self.solid.faces[self.faces[face].source as usize].label
    }

    /// Out of the solid at `p` on this face.
    pub fn normal(&self, face: usize, p: V3) -> V3 {
        self.solid.faces[self.faces[face].source as usize].normal(p)
    }

    fn measure(&mut self, face_of: &[u32]) {
        let rule = rule();
        let solid = &self.solid;
        // Facet edges between two faces run along both surfaces; others along their own.
        let mut other: FxMap<(u32, u32), u32> = with_room(solid.sides());
        for (i, facet) in solid.facets.iter().enumerate() {
            for (a, b) in edges_of(&facet.loops) {
                other.insert((b, a), i as u32);
            }
        }
        // Volumes are measured from a corner of the solid, so a far-off part loses no digits.
        let base = solid.points.first().copied().unwrap_or(V3::ZERO);
        let mut whole = Sums::default();
        // Beside an edge that is not on both surfaces a face has no size.
        let mut sure = true;
        // Where an edge of a free-form face runs, worked out once for both sides of it.
        let mut runs: FxMap<(u32, u32), Vec<[V3; NODES]>> = FxMap::default();
        for (f, face) in self.faces.iter_mut().enumerate() {
            let record = &solid.faces[face.source as usize];
            let mut sums = Sums::default();
            let mut best = (-1.0, V3::ZERO);
            for &i in &face.facets {
                let facet = &solid.facets[i as usize];
                let near = facet.loops[0].iter().fold(V3::ZERO, |s, &v| s + solid.points[v as usize])
                    * (1.0 / facet.loops[0].len() as f64);
                let chart = record.surface.chart(near);
                let mut part = Sums::default();
                let sheet = record.surface.free().map(|s| (s, sheet(s, facet, &solid.points)));
                for (k, (a, b)) in edges_of(&facet.loops).enumerate() {
                    let across = other.get(&(a, b)).copied();
                    let neighbour = across.map(|j| (face_of[j as usize], solid.facets[j as usize].face));
                    let mut on = [&record.surface, &record.surface];
                    let mut surfaces = 1;
                    if let Some((g, source)) = neighbour
                        && g != f as u32
                    {
                        on[1] = &solid.faces[source as usize].surface;
                        surfaces = 2;
                    }
                    let mut nodes = None;
                    if surfaces == 2 && on.iter().any(|s| s.free().is_some()) {
                        let (p, q) = (solid.points[a as usize], solid.points[b as usize]);
                        nodes = Some(match runs.remove(&edge_key(a, b)) {
                            // The other face had it the other way.
                            Some(mut run) => {
                                run.reverse();
                                run.iter_mut().for_each(|nodes| nodes.reverse());
                                run
                            }
                            None => {
                                let mut run = Vec::new();
                                let other = across.map_or(facet.at, |j| solid.facets[j as usize].at);
                                let near = [facet.at, other].map(|q| Some((q.x, q.y)));
                                sure &= exact_run(rule, &on, &near, [p, q], &mut run);
                                runs.insert(edge_key(a, b), run.clone());
                                run
                            }
                        });
                    }
                    if let Some((s, sheet)) = &sheet {
                        let from = facet.at.x;
                        for path in sheet[k].paths(s, nodes.as_deref()) {
                            path_integral(rule, s, &path, from, base, &mut part);
                        }
                        continue;
                    }
                    let whole = [solid.points[a as usize], solid.points[b as usize]];
                    for nodes in nodes.iter().flatten().map(Some).chain(nodes.is_none().then_some(None)) {
                        let [a, b] = nodes.map_or(whole, |nodes| [nodes[0], nodes[NODES - 1]]);
                        edge_integral(rule, &chart, &on[..surfaces], nodes, a, b, record, base, &mut part);
                    }
                }
                // An inward surface is walked backwards, which makes its area negative; for the
                // volume terms that is the sign they need.
                if record.flip {
                    part.0[..4].iter_mut().for_each(|p| *p = -*p);
                }
                for (s, p) in sums.0.iter_mut().zip(part.0) {
                    *s += p;
                }
                let size = part.0[0].abs();
                if size > best.0 {
                    let axes = facet.flat.axes();
                    let shape: Vec<Vec<_>> = facet
                        .loops
                        .iter()
                        .map(|l| l.iter().map(|&v| crate::surface::flatten(axes, solid.points[v as usize])).collect())
                        .collect();
                    if let Some(p) = crate::arrange::interior_point(&shape) {
                        best = (size, record.surface.project(facet.flat.point(axes, p)));
                    }
                }
            }
            face.area = sums.0[0];
            face.centroid = v3(sums.0[1], sums.0[2], sums.0[3]) * (1.0 / sums.0[0]) + base;
            face.inside = best.1;
            for (s, p) in whole.0.iter_mut().zip(sums.0) {
                *s += p;
            }
        }
        if !sure {
            whole = Sums([f64::NAN; 8]);
        }
        self.area = whole.0[0];
        self.volume = whole.0[4];
        self.centre = v3(whole.0[5], whole.0[6], whole.0[7]) * (1.0 / whole.0[4]) + base;
    }

    /// Orders each face's edges into loops, the one enclosing the most first.
    fn trace_loops(&mut self) {
        let mut around: Vec<Vec<(u32, bool)>> = vec![Vec::new(); self.faces.len()];
        for (e, edge) in self.edges.iter().enumerate() {
            around[edge.faces[0] as usize].push((e as u32, true));
            around[edge.faces[1] as usize].push((e as u32, false));
        }
        let base = self.solid.points.first().copied().unwrap_or(V3::ZERO);
        for (f, mut rest) in around.into_iter().enumerate() {
            let mut loops: Vec<Vec<(u32, bool)>> = Vec::new();
            while let Some(first) = rest.pop() {
                let ends = |(e, forward): (u32, bool)| {
                    let v = self.edges[e as usize].vertices;
                    if forward { (v[0], v[1]) } else { (v[1], v[0]) }
                };
                let mut chain = vec![first];
                let (start, mut at) = ends(first);
                while at != start {
                    let Some(i) = rest.iter().position(|&x| ends(x).0 == at) else { break };
                    let next = rest.swap_remove(i);
                    at = ends(next).1;
                    chain.push(next);
                }
                loops.push(chain);
            }
            let around = |l: &Vec<(u32, bool)>| {
                let turn = l.iter().fold(V3::ZERO, |sum, (e, forward)| {
                    let ends = self.edges[*e as usize].points.windows(2);
                    let part = ends.fold(V3::ZERO, |s, w| s + (w[0] - base).cross(w[1] - base));
                    if *forward { sum + part } else { sum - part }
                });
                turn.len()
            };
            loops.sort_by(|a, b| around(b).total_cmp(&around(a)));
            self.faces[f].loops = loops;
        }
    }

    /// The same for the faces that a seam closes. The seam is walked both ways, and a whole circle
    /// begins and ends on it, so what comes next is asked of the facets round the vertex.
    fn trace_seamed(&mut self, face_of: &[u32], parts: &Parts) {
        let mut seamed = vec![false; self.faces.len()];
        for edge in self.edges.iter().filter(|e| e.faces[0] == e.faces[1]) {
            seamed[edge.faces[0] as usize] = true;
        }
        if !seamed.contains(&true) {
            return;
        }
        let mut after: FxMap<(u32, u32), u32> = FxMap::default();
        let mut starts: Vec<((u32, u32), u32)> = Vec::new();
        for (i, facet) in self.solid.facets.iter().enumerate() {
            for points in &facet.loops {
                let n = points.len();
                for k in 0..n {
                    let (a, b) = (points[k], points[(k + 1) % n]);
                    after.insert((a, b), points[(k + 2) % n]);
                    if seamed[face_of[i] as usize] && parts.contains_key(&(a, b)) {
                        starts.push(((a, b), face_of[i]));
                    }
                }
            }
        }
        starts.sort_unstable();
        let mut done: FxMap<(u32, u32), ()> = FxMap::default();
        let mut found = vec![Vec::new(); self.faces.len()];
        for (start, f) in starts {
            if done.contains_key(&start) {
                continue;
            }
            let mut chain: Vec<(u32, bool)> = Vec::new();
            let mut at = start;
            while done.insert(at, ()).is_none() {
                let part = parts[&at];
                // A whole edge again straight after itself is a closed one gone round once.
                if chain.last() != Some(&part) {
                    chain.push(part);
                }
                let mut next = (at.1, after[&at]);
                while !parts.contains_key(&next) {
                    next = (next.0, after[&(next.1, next.0)]);
                }
                at = next;
            }
            if chain.len() > 1 && chain.first() == chain.last() {
                chain.pop();
            }
            found[f as usize].push(chain);
        }
        for (f, mut loops) in found.into_iter().enumerate().filter(|(f, _)| seamed[*f]) {
            // The seam is in the outer one.
            loops.sort_by_key(|l| !l.iter().any(|(e, _)| self.edges[*e as usize].faces == [f as u32; 2]));
            self.faces[f].loops = loops;
        }
    }

    /// How far it, or a face or edge of it, goes along each of these axes.
    pub fn reach(&self, part: Extent, axes: [V3; 3]) -> Bounds {
        let along = |p: V3| v3(p.dot(axes[0]), p.dot(axes[1]), p.dot(axes[2]));
        let rim = |i: usize| self.solid.facets[i].loops[0].iter().map(|v| along(self.solid.points[*v as usize]));
        let mut bounds = match part {
            Extent::Whole => Bounds::of((0..self.solid.facets.len()).flat_map(rim)),
            Extent::Face(f) => Bounds::of(self.faces[f].facets.iter().flat_map(|i| rim(*i as usize))),
            Extent::Edge(e) => Bounds::of(self.edges[e].points.iter().map(|p| along(*p))),
        };
        // A curved face can bulge past every facet point: step onto the surface's own extremes.
        for (f, face) in self.faces.iter().enumerate() {
            if !matches!(part, Extent::Whole) && !matches!(part, Extent::Face(only) if only == f) {
                continue;
            }
            let record = &self.solid.faces[face.source as usize];
            if record.surface.is_plane() {
                continue;
            }
            // The facet with the outermost point can lean over: a free-form one both ways at once, and those of
            // the ball in a rounded corner are as long as that is wide.
            let least = if record.surface.free().is_some() { 0.97 } else { 0.9 };
            for axis in axes {
                for sign in [1.0, -1.0] {
                    let to = axis * sign;
                    for &i in &face.facets {
                        let facet = &self.solid.facets[i as usize];
                        // The extreme is where the normal is the axis direction; only a facet
                        // whose normal is close to it can hold it.
                        let n = if record.flip { -facet.flat.n } else { facet.flat.n };
                        if n.dot(to) < least {
                            continue;
                        }
                        // Many facets near a flat top find the same one, and whether it is on the face takes long.
                        let further =
                            |p: V3| bounds.min.min(along(p)) != bounds.min || bounds.max.max(along(p)) != bounds.max;
                        if let Some(p) = extreme(&record.surface, to, self.solid.points[facet.loops[0][0] as usize])
                            && further(p)
                            && match record.surface.free() {
                                Some(s) => {
                                    let foot = s.foot(p, None);
                                    self.over_free(s, f, &p, v2(foot.u, foot.v))
                                }
                                None => self.spans(facet, &record.surface, p),
                            }
                        {
                            bounds.min = bounds.min.min(along(p));
                            bounds.max = bounds.max.max(along(p));
                        }
                    }
                }
            }
        }
        let within = bounds;
        let mut take = |p: V3| bounds = bounds.join(&Bounds::of([along(p)].into_iter()));
        for (e, edge) in self.edges.iter().enumerate() {
            let its = match part {
                Extent::Whole => true,
                Extent::Face(f) => edge.faces.contains(&(f as u32)),
                Extent::Edge(only) => only == e,
            };
            if !its {
                continue;
            }
            let on = edge.faces.map(|f| self.surface(f as usize));
            let free_form = edge.curve != EdgeCurve::Line && on.iter().any(|s| s.free().is_some());
            if free_form {
                bulge(edge, &on, &axes, &mut take);
            }
            let (frame, long, short, start, sweep) = match &edge.curve {
                EdgeCurve::Line => continue,
                EdgeCurve::Circle { frame, r, start, sweep } => (frame, *r, *r, start, sweep),
                EdgeCurve::Ellipse { frame, major, minor, start, sweep } => (frame, *major, *minor, start, sweep),
                EdgeCurve::Free if free_form => continue,
                EdgeCurve::Free => {
                    edge.turns(&on, &axes, &within).into_iter().for_each(&mut take);
                    continue;
                }
            };
            for axis in axes {
                let (x, y) = (long * frame.x.dot(axis), short * frame.y.dot(axis));
                for a in [y.atan2(x), y.atan2(x) + std::f64::consts::PI] {
                    if (a - start).rem_euclid(TAU) <= *sweep {
                        take(frame.point(v3(long * a.cos(), short * a.sin(), 0.0)));
                    }
                }
            }
        }
        bounds
    }

    /// Whether the part of a round face that a facet stands for holds `p`. A point on a curved face can fall
    /// between two neighbouring facets, or beside the one it belongs to, when it is looked at from straight
    /// above. In the angles of the face itself the facets fit together.
    fn spans(&self, facet: &crate::solid::Facet, surface: &Surface, p: V3) -> bool {
        let chart = surface.chart(p);
        let place = |p: V3| {
            let (u, v) = chart.uv(p);
            // `p` is at the angle 0. What is on the far side goes past where the angles start again.
            u.filter(|u| u.abs() < 2.0).map(|u| v2(u, v))
        };
        let shape: Option<Vec<Vec<_>>> =
            facet.loops.iter().map(|l| l.iter().map(|&v| place(self.solid.points[v as usize])).collect()).collect();
        let (Some(shape), Some(q)) = (shape, place(p)) else { return false };
        crate::arrange::inside(q, shape.iter().map(Vec::as_slice))
            || crate::arrange::near_boundary(q, shape.iter().map(Vec::as_slice), 1e-7)
    }

    fn over_facet(&self, facet: &crate::solid::Facet, p: V3) -> bool {
        let axes = facet.flat.axes();
        let shape: Vec<Vec<_>> = facet
            .loops
            .iter()
            .map(|l| l.iter().map(|&v| crate::surface::flatten(axes, self.solid.points[v as usize])).collect())
            .collect();
        let q = crate::surface::flatten(axes, p);
        crate::arrange::inside(q, shape.iter().map(Vec::as_slice))
            || crate::arrange::near_boundary(q, shape.iter().map(Vec::as_slice), 1e-7)
    }

    /// The face whose surface runs through `p`, or the nearest within `reach`.
    pub fn face_at(&self, p: V3, reach: f64) -> Option<usize> {
        let near = |f: usize| Some((self.off_face(f, p).filter(|d| *d <= reach)?, f));
        (0..self.faces.len()).filter_map(near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, f)| f)
    }

    /// How far a point is from a face, if it is over that face at all.
    pub fn off_face(&self, f: usize, p: V3) -> Option<f64> {
        let surface = self.surface(f);
        let q = surface.project(p);
        if let Some(s) = surface.free() {
            let foot = s.foot(p, None);
            return self.over_free(s, f, &foot.p, v2(foot.u, foot.v)).then(|| foot.p.dist(p));
        }
        let over = self.faces[f].facets.iter().any(|&i| {
            let facet = &self.solid.facets[i as usize];
            let slack = 0.02 * self.solid.facet_bounds(facet).size().max(1e-6);
            facet.flat.dist(q).abs() < slack && self.over_facet(facet, q)
        });
        over.then(|| surface.dist(p).abs())
    }

    /// Whether a point of a free-form surface is on the face, which its parameters say best.
    fn over_free(&self, s: &Nurbs, f: usize, p: &V3, at: V2) -> bool {
        self.faces[f].facets.iter().any(|&i| {
            let facet = &self.solid.facets[i as usize];
            let bounds = self.solid.facet_bounds(facet);
            let slack = 0.05 * bounds.size().max(1e-6);
            let gap = (bounds.min - *p).max(*p - bounds.max);
            if gap.x.max(gap.y).max(gap.z) > slack || facet.flat.dist(*p).abs() > slack {
                return false;
            }
            let centre = facet.at;
            let sheet = sheet(s, facet, &self.solid.points);
            let mut sheet = sheet.into_iter();
            let shape: Vec<Vec<V2>> = (facet.loops.iter())
                .map(|l| sheet.by_ref().take(l.len()).flat_map(|side| [side.corner, side.from]).collect())
                .collect();
            // Both parameters as lengths, so that near means the same for each.
            let c = s.at(centre.x, centre.y);
            let scale = |q: V2| v2((q.x - centre.x) * c.du.len(), (q.y - centre.y) * c.dv.len());
            let shape: Vec<Vec<V2>> = shape.iter().map(|l| l.iter().map(|q| scale(*q)).collect()).collect();
            let q = scale(v2(s.unwound(0, at.x, centre.x), s.unwound(1, at.y, centre.y)));
            crate::arrange::inside(q, shape.iter().map(Vec::as_slice))
                || crate::arrange::near_boundary(q, shape.iter().map(Vec::as_slice), 1e-3 * bounds.size())
        })
    }

    /// An edge as a B-spline: exactly where it can be, and else within 1e-6 cm of both surfaces. Where a
    /// free-form one is not met like that there is an error, and on others the nearest there is.
    pub fn spline(&self, edge: usize) -> Result<NurbsCurve> {
        let edge = &self.edges[edge];
        let on = edge.faces.map(|f| self.surface(f as usize));
        self.formula(edge).map_or_else(|| fitted(&edge.points, &on), Ok)
    }

    /// An edge as the B-spline that Fusion has for it, with its control points: a line, a part of a circle or an
    /// ellipse, or a curve of one of its surfaces where a parameter stands still. None for any other, and for one
    /// that was cut inside a free-form face, which Fusion has points of its own for.
    pub fn exact(&self, edge: usize) -> Option<NurbsCurve> {
        let edge = &self.edges[edge];
        if edge.inside && edge.curve != EdgeCurve::Line { None } else { self.formula(edge) }
    }

    fn formula(&self, edge: &Edge) -> Option<NurbsCurve> {
        match &edge.curve {
            EdgeCurve::Line => Some(NurbsCurve::line(edge.points[0], edge.points[edge.points.len() - 1])),
            EdgeCurve::Circle { frame, r, start, sweep } => Some(NurbsCurve::arc(frame, *r, *start, *sweep)),
            EdgeCurve::Ellipse { frame, major, minor, start, sweep } => {
                let round = NurbsCurve::arc(&Frame::WORLD, 1.0, *start, *sweep);
                let points = round.points.iter().map(|p| frame.point(v3(p.x * major, p.y * minor, 0.0))).collect();
                Some(NurbsCurve { points, ..round })
            }
            EdgeCurve::Free => {
                let on = edge.faces.map(|f| self.surface(f as usize));
                on.iter().find_map(|s| still(s.free()?, &edge.points, &on))
            }
        }
    }
}

/// The edges of facets where free-form faces close on themselves.
pub(crate) type Seams = FxMap<(u32, u32), ()>;

pub(crate) fn seams(solid: &Solid) -> Seams {
    let mut out = Seams::default();
    let mut seen: FxMap<(u32, u32), u32> = FxMap::default();
    for (i, facet) in solid.facets.iter().enumerate() {
        let surface = solid.faces[facet.face as usize].surface.free();
        let Some(s) = surface.filter(|s| s.closed() != [false; 2]) else { continue };
        for (a, b) in edges_of(&facet.loops) {
            let Some(j) = seen.insert(edge_key(a, b), i as u32) else { continue };
            let other = &solid.facets[j as usize];
            // The facets on its two sides are at the two ends of the parameter.
            let (p, q) = (facet.at, other.at);
            if other.face == facet.face && (s.unwound(0, q.x, p.x) != q.x || s.unwound(1, q.y, p.y) != q.y) {
                out.insert(edge_key(a, b), ());
            }
        }
    }
    out
}

/// Where the middle of a facet is on its surface.
pub(crate) fn centre(s: &Nurbs, facet: &Facet, points: &[V3]) -> V2 {
    let sum = facet.loops[0].iter().fold(V3::ZERO, |sum, &v| sum + points[v as usize]);
    let foot = s.foot(sum * (1.0 / facet.loops[0].len() as f64), None);
    v2(foot.u, foot.v)
}

/// A side of a facet in the parameters of its surface.
struct SideRun {
    /// The end of the side before it: another place only at a border that is a point.
    corner: V2,
    from: V2,
    to: V2,
}

/// The sides of a facet in the parameters of its surface, in the order of its edges. Where that
/// closes, they are on the same side of the seam as the facet is.
fn sheet(s: &Nurbs, facet: &Facet, points: &[V3]) -> Vec<SideRun> {
    let centre = facet.at;
    let mut out: Vec<SideRun> = Vec::new();
    for ring in &facet.loops {
        let n = ring.len();
        let at: Vec<V2> = ring
            .iter()
            .map(|&v| {
                let foot = s.place_of(points[v as usize], (centre.x, centre.y));
                v2(s.unwound(0, foot.u, centre.x), s.unwound(1, foot.v, centre.y))
            })
            .collect();
        // At a border that is a point the other parameter means nothing: it is that of the neighbour.
        let beside = |i: usize, j: usize| match s.pole_at(at[i].x, at[i].y) {
            Some((0, _)) => v2(at[i].x, at[j].y),
            Some(_) => v2(at[j].x, at[i].y),
            None => at[i],
        };
        for i in 0..n {
            let (before, next) = ((i + n - 1) % n, (i + 1) % n);
            out.push(SideRun { corner: beside(i, before), from: beside(i, next), to: beside(next, i) });
        }
    }
    out
}

/// Exact nodes along the edge of a facet, in as many pieces as it takes for a polynomial through them
/// to be as good as exact in between. Most take one; one that grazes the other surface bends more.
/// False if that does not help: then the two ends are not on one line of the exact shape.
/// `places` are those of the facets beside it.
fn exact_run(rule: &Rule, on: &[&Surface], places: &[Place], [a, b]: [V3; 2], out: &mut Vec<[V3; NODES]>) -> bool {
    let off = |i: usize, p: V3| off(on[i], places[i], p);
    let border = (0..on.len()).find_map(|i| {
        let run = Border::through(on[i].free()?, places[i]?, a, b)?;
        let both = |t: f64| (0..on.len()).all(|j| j == i || off(j, run.nearest(a.lerp(b, t))) < WELD);
        [0.1, 0.5, 0.9].into_iter().all(both).then_some(run)
    });
    let fits = match border {
        Some(border) => run_through(rule, &|p| border.nearest(p), a, b, 0, out),
        None => run_through(rule, &|p| settle_near(p, on, places), a, b, 0, out),
    };
    fits && out.iter().flatten().all(|p| (0..on.len()).all(|i| off(i, *p) < 1e-6))
}

/// How far a point is from a surface, if it is on that near a place that is known, and else about so far.
fn off(surface: &Surface, place: Place, p: V3) -> f64 {
    match (surface.free(), place) {
        (Some(s), Some(near)) => s.place_of(p, near).p.dist(p),
        _ => surface.dist(p).abs(),
    }
}

/// A piece of a border of a surface. Two surfaces that meet there can be so level with one another that nothing
/// else says where.
struct Border<'a> {
    s: &'a Nurbs,
    side: Side,
    from: (V3, f64),
    to: (V3, f64),
}

impl Border<'_> {
    /// The one that both points are on, if there is one.
    fn through(s: &Nurbs, near: (f64, f64), a: V3, b: V3) -> Option<Border<'_>> {
        let feet = [a, b].map(|p| s.place_of(p, near));
        SIDES.into_iter().filter(|side| !s.is_pole(*side)).find_map(|side| {
            let along = |i: usize| {
                let (dir, near) = (1 - side.0, [near.0, near.1][1 - side.0]);
                let (t, on) = s.foot_on(side, [a, b][i], [feet[i].u, feet[i].v][dir]);
                (on.p.dist([a, b][i]) < 1e-9).then(|| s.unwound(dir, t, near))
            };
            Some(Border { s, side, from: (a, along(0)?), to: (b, along(1)?) })
        })
    }

    /// The point of it that is nearest to one beside the chord.
    fn nearest(&self, p: V3) -> V3 {
        let ((a, from), (b, to)) = (self.from, self.to);
        let part = (p - a).dot(b - a) / (b - a).dot(b - a);
        self.s.foot_on(self.side, p, from + (to - from) * part).1.p
    }
}

/// The nodes of a run whose points `onto` finds from beside them.
fn run_through(rule: &Rule, onto: &dyn Fn(V3) -> V3, a: V3, b: V3, depth: usize, out: &mut Vec<[V3; NODES]>) -> bool {
    let nodes: [V3; NODES] = std::array::from_fn(|i| match i {
        0 => a,
        _ if i == NODES - 1 => b,
        _ => onto(a.lerp(b, rule.t[i])),
    });
    let t = (rule.t[1] + rule.t[2]) * 0.5;
    let through = (0..NODES).fold(V3::ZERO, |sum, i| {
        let others = (0..NODES).filter(|&k| k != i);
        sum + nodes[i] * others.map(|k| (t - rule.t[k]) / (rule.t[i] - rule.t[k])).product::<f64>()
    });
    let off = onto(a.lerp(b, t)).dist(through);
    if depth < 6 && a.dist(b) > 1e-5 && off > 1e-9 {
        let middle = nodes[NODES / 2];
        let first = run_through(rule, onto, a, middle, depth + 1, out);
        run_through(rule, onto, middle, b, depth + 1, out) && first
    } else {
        out.push(nodes);
        off < 1e-6
    }
}

/// Whether a solid with free-form faces is what its surfaces say, and not only its facets.
pub(crate) fn holds_true(solid: &Solid) -> bool {
    let points = settled_points(solid);
    edges_run_true(solid, &points) && triangles_lie_true(solid, points) && faces_have_sizes(Brep::traced(solid))
}

/// Whether every face has a size, and every edge of a free-form one a length and a curve.
fn faces_have_sizes((mut brep, face_of): (Brep, Vec<u32>)) -> bool {
    let at = |v: u32| brep.solid.points[v as usize];
    let size = |i: &u32| -> f64 {
        let facet = &brep.solid.facets[*i as usize];
        let base = at(facet.loops[0][0]);
        edges_of(&facet.loops).map(|(a, b)| (at(a) - base).cross(at(b) - base).dot(facet.flat.n) * 0.5).sum()
    };
    // Between two ways to divide one curve is a face that only the facets have. So where they show no more
    // than there can be between them and the edges, the size is measured.
    let faces: Vec<(f64, f64, f64)> = (brep.faces.iter())
        .map(|f| {
            let (mut long, mut room) = (0.0, 0.0);
            for edge in f.loops.iter().flatten().map(|(e, _)| &brep.edges[*e as usize]) {
                for step in edge.points.windows(2).map(|w| w[0].dist(w[1])) {
                    long += step;
                    room += if edge.curve == EdgeCurve::Line { 0.0 } else { 0.05 * step * step };
                }
            }
            // A face without an edge is a body, or two facets with nothing between them.
            (f.facets.iter().map(size).sum(), if long > 0.0 { room } else { f64::INFINITY }, long)
        })
        .collect();
    if faces.iter().any(|(size, room, _)| size <= room) {
        brep.measure(&face_of);
    }
    // No edge is known any closer than this.
    let wide = |(face, (size, room, long)): (&BrepFace, &(f64, f64, f64))| {
        (if size <= room { face.area } else { *size }) > f64::max(1e-6 * long, 1e-12)
    };
    if !brep.faces.iter().zip(&faces).all(wide) {
        return false;
    }
    let free = |e: &Edge| e.faces.iter().any(|f| brep.surface(*f as usize).free().is_some());
    let mut edges = brep.edges.iter().enumerate().filter(|(_, e)| free(e));
    edges.all(|(i, e)| e.length > 1e-6 && brep.spline(i).is_ok())
}

/// Whether the triangles of a solid still close, and none is folded over, once their points are where they
/// belong. A facet can be so narrow that the way there takes one side of it past another, and as much as
/// that hides nothing.
fn triangles_lie_true(solid: &Solid, points: Vec<V3>) -> bool {
    let settled = Solid { points, facets: solid.facets.clone(), faces: Vec::new() };
    let triangles = settled.triangles();
    let mut normals: Vec<Option<V3>> = vec![None; solid.facets.len()];
    let mut narrow = 0.0;
    let size = solid.bounds().size();
    closes(&triangles)
        && triangles.iter().all(|(t, i)| {
            let facet = &solid.facets[*i as usize];
            let [a, b, c] = t.map(|v| settled.points[v as usize]);
            let across = (b - a).cross(c - a);
            let long = a.dist(b).max(b.dist(c)).max(c.dist(a));
            if across.len() < 1e-9 * long {
                return true;
            }
            let n = *normals[*i as usize].get_or_insert_with(|| {
                let face = &solid.faces[facet.face as usize];
                match face.surface.free() {
                    Some(s) => s.normal_at(facet.at.x, facet.at.y) * if face.flip { -1.0 } else { 1.0 },
                    None => face.normal((a + b + c) * (1.0 / 3.0)),
                }
            });
            if across.dot(n) > 0.0 {
                return true;
            }
            narrow += across.len() * 0.5;
            let moved = t.map(|v| settled.points[v as usize].dist(solid.points[v as usize]));
            across.len() <= long * (WELD + 4.0 * moved[0].max(moved[1]).max(moved[2])) && narrow < 2e-4 * size * size
        })
}

/// Whether each side of a triangle has one other triangle beyond it.
pub(crate) fn closes(triangles: &[([u32; 3], u32)]) -> bool {
    let mut sides: FxMap<(u32, u32), ()> = FxMap::default();
    let once = triangles
        .iter()
        .all(|([a, b, c], _)| [(*a, *b), (*b, *c), (*c, *a)].into_iter().all(|side| sides.insert(side, ()).is_none()));
    once && sides.keys().all(|(a, b)| sides.contains_key(&(*b, *a)))
}

/// Whether the edges of free-form faces are where the surfaces beside them meet. They are not where
/// faces come so close to touching that the facets join up the wrong pieces.
fn edges_run_true(solid: &Solid, points: &[V3]) -> bool {
    let mut first: FxMap<(u32, u32), &Facet> = FxMap::default();
    // How far each piece of an edge goes the way the surfaces say, and which pieces touch.
    let mut ends: FxMap<(u32, (u32, u32)), Vec<u32>> = FxMap::default();
    let mut steps = Vec::new();
    let mut run = Vec::new();
    for facet in &solid.facets {
        for (a, b) in edges_of(&facet.loops) {
            let Some(other) = first.insert(edge_key(a, b), facet) else { continue };
            let on = [facet, other].map(|f| &solid.faces[f.face as usize].surface);
            if other.face == facet.face || on.iter().all(|s| s.free().is_none()) {
                continue;
            }
            let (p, q) = (points[a as usize], points[b as usize]);
            run.clear();
            let near = [facet, other].map(|f| Some((f.at.x, f.at.y)));
            if !exact_run(rule(), &on, &near, [p, q], &mut run) {
                return false;
            }
            let [from, to] = [p, q].map(|p| on[0].normal(p).cross(on[1].normal(p)));
            for v in [a, b] {
                ends.entry((v, edge_key(facet.face, other.face))).or_default().push(steps.len() as u32);
            }
            // Faces that go on in one another say nothing. Nor does a straight step: the fold there can turn from
            // outward to inward. One that goes back folds the triangles beside it, too.
            let way = (q - p).unit();
            let straight = run.iter().flatten().all(|n| (*n - p).cross(way).len() < 1e-9);
            let long = if straight || (from + to).len() < 1e-5 { 0.0 } else { p.dist(q) };
            steps.push((q - p).dot(from + to).signum() * long);
        }
    }
    let mut sets = Sets::new(steps.len());
    for steps in ends.values() {
        // Where more than two meet, each is an edge of its own.
        if let [one, two] = steps[..] {
            sets.join(one, two);
        }
    }
    let mut ways: FxMap<u32, [f64; 2]> = FxMap::default();
    for (i, step) in steps.iter().enumerate() {
        ways.entry(sets.find(i as u32)).or_default()[usize::from(*step < 0.0)] += step.abs();
    }
    // Points close to the corners of facets can change places. More than that is out and back again.
    ways.values().all(|[on, back]| on.min(*back) <= 0.1 * on.max(*back))
}

/// A line in the parameters of a surface: straight, or through nodes.
enum Path {
    Straight(V2, V2),
    Through([V2; NODES]),
}

impl Path {
    /// The place at `t` from 0 to 1, and how it moves.
    fn at(&self, rule: &Rule, t: f64) -> (V2, V2) {
        match self {
            Path::Straight(a, b) => (*a + (*b - *a) * t, *b - *a),
            Path::Through(nodes) => {
                let (mut p, mut d) = (v2(0.0, 0.0), v2(0.0, 0.0));
                for (i, node) in nodes.iter().enumerate() {
                    let others = || (0..NODES).filter(move |&k| k != i);
                    let part = |k: usize| (t - rule.t[k]) / (rule.t[i] - rule.t[k]);
                    let slope = |k: usize| {
                        let rest: f64 = others().filter(|&m| m != k).map(part).product();
                        rest / (rule.t[i] - rule.t[k])
                    };
                    p = p + *node * others().map(part).product::<f64>();
                    d = d + *node * others().map(slope).sum::<f64>();
                }
                (p, d)
            }
        }
    }
}

impl SideRun {
    /// What to integrate along for this side. Between facets of one face any line will do that both
    /// go along, and a border of the surface is straight; a cut goes through its nodes.
    fn paths(&self, s: &Nurbs, cut: Option<&[[V3; NODES]]>) -> Vec<Path> {
        let mut out = Vec::with_capacity(2);
        if self.corner.dist(self.from) > 0.0 {
            out.push(Path::Straight(self.corner, self.from));
        }
        let near = |p: V3, from: V2| {
            let foot = s.place_of(p, (from.x, from.y));
            v2(s.unwound(0, foot.u, from.x), s.unwound(1, foot.v, from.y))
        };
        let Some(cut) = cut else {
            out.push(Path::Straight(self.from, self.to));
            return out;
        };
        let middle = near(cut[cut.len() / 2][NODES / 2], (self.from + self.to) * 0.5);
        let on_border = SIDES.into_iter().any(|side| {
            let (low, high) = s.range(side.0);
            [self.from, middle, self.to].iter().all(|q| ([q.x, q.y][side.0] - s.end(side)).abs() < 1e-7 * (high - low))
        });
        if on_border {
            out.push(Path::Straight(self.from, self.to));
            return out;
        }
        let mut last = self.from;
        for (k, nodes) in cut.iter().enumerate() {
            let mut at = [last; NODES];
            for i in 1..NODES {
                at[i] = if i == NODES - 1 && k == cut.len() - 1 { self.to } else { near(nodes[i], at[i - 1]) };
            }
            last = at[NODES - 1];
            out.push(Path::Through(at));
        }
        out
    }
}

/// Adds `∮ G dv` along a path over a free-form surface, where G is the integral along u from
/// `from`. Between knots everything is smooth, so that is what is integrated over at a time.
fn path_integral(rule: &Rule, s: &Nurbs, path: &Path, from: f64, base: V3, out: &mut Sums) {
    let mut stops = vec![0.0, 1.0];
    for dir in 0..2 {
        let of = |t: f64| {
            let q = path.at(rule, t).0;
            [q.x, q.y][dir]
        };
        let nodes: [f64; NODES] = rule.t.map(of);
        for (knot, _) in &s.spans(dir)[1..] {
            for i in 1..NODES {
                if (nodes[i - 1] - knot) * (nodes[i] - knot) < 0.0 {
                    let (mut low, mut high) = (rule.t[i - 1], rule.t[i]);
                    for _ in 0..40 {
                        let middle = (low + high) * 0.5;
                        let over = (of(middle) - knot) * (nodes[i] - knot) > 0.0;
                        *(if over { &mut high } else { &mut low }) = middle;
                    }
                    stops.push((low + high) * 0.5);
                } else if i < NODES - 1 && nodes[i] == *knot {
                    stops.push(rule.t[i]);
                }
            }
        }
    }
    stops.sort_by(f64::total_cmp);
    // So much of an area, a volume and what is a length more is nothing.
    let size = s.size();
    let room = [2, 3, 3, 3, 3, 4, 4, 4].map(|k| 1e-11 * size.powi(k));
    let mut across = |t: f64| {
        let (at, along) = path.at(rule, t);
        let mut sums = Sums::default();
        if along.y == 0.0 {
            return sums;
        }
        let (low, high) = (from.min(at.x), from.max(at.x));
        let mut ends = vec![low];
        ends.extend(s.spans(0)[1..].iter().map(|(knot, _)| *knot).filter(|knot| low < *knot && *knot < high));
        ends.push(high);
        let mut density = |u: f64| {
            let spot = s.at(u, at.y);
            let n = spot.du.cross(spot.dv) * (along.y * (at.x - from).signum());
            let q = spot.p - base;
            let area = n.len().copysign(along.y * (at.x - from));
            let squares = v3(0.5 * q.x * q.x * n.x, 0.5 * q.y * q.y * n.y, 0.5 * q.z * q.z * n.z);
            Sums([area, area * q.x, area * q.y, area * q.z, q.dot(n) / 3.0, squares.x, squares.y, squares.z])
        };
        for span in ends.windows(2) {
            summed(rule, &room, span[0], span[1], 0, &mut density, &mut sums);
        }
        sums
    };
    for w in stops.windows(2).filter(|w| w[1] - w[0] > 1e-12) {
        summed(rule, &room, w[0], w[1], 0, &mut across, out);
    }
}

/// Adds the integral from `a` to `b`, halved until it is as good as exact. Weights far from one another
/// put most of a surface in a small part of its parameters. Where halving does not help there is no
/// number, and [`Brep::check_measures`] says so.
fn summed(
    rule: &Rule,
    room: &[f64; 8],
    a: f64,
    b: f64,
    depth: usize,
    of: &mut impl FnMut(f64) -> Sums,
    out: &mut Sums,
) {
    let values = rule.g.map(|(x, _)| of(a + (b - a) * x));
    let mut sums = [0.0; 8];
    let done = (0..8).all(|k| {
        let part = |i: usize| values[i].0[k] * (b - a);
        sums[k] = (0..5).map(|i| rule.g[i].1 * part(i)).sum();
        let whole: f64 = (0..5).map(|i| rule.g[i].1 * part(i).abs()).sum();
        // What is left out begins at the tenth polynomial, so it is far less than the square of these.
        let rest = rule.high.iter().map(|high| (0..5).map(|i| high[i] * part(i)).sum::<f64>().abs()).sum::<f64>();
        rest * rest <= room[k] * whole
    });
    let hopeless = depth == 40 || sums.iter().any(|s| s.is_nan());
    if hopeless {
        sums = [f64::NAN; 8];
    }
    if done || hopeless {
        out.0.iter_mut().zip(sums).for_each(|(sum, part)| *sum += part);
        return;
    }
    let middle = (a + b) * 0.5;
    summed(rule, room, a, middle, depth + 1, of, out);
    summed(rule, room, middle, b, depth + 1, of, out);
}

/// Takes the points where an edge of a free-form face goes furthest along these axes, also between those it
/// is known at.
fn bulge(edge: &Edge, on: &[&Surface; 2], axes: &[V3], mut take: impl FnMut(V3)) {
    let points = &edge.points;
    let n = points.len();
    for axis in axes {
        for to in [*axis, -*axis] {
            let Some(i) = (0..n).max_by(|&i, &j| points[i].dot(to).total_cmp(&points[j].dot(to))) else { continue };
            for w in points[i.saturating_sub(1)..(i + 2).min(n)].windows(2) {
                let near = places(settled_between(w[0], w[1], 0.5, on), on);
                let at = |t: f64| settle_near(w[0].lerp(w[1], t), on, &near);
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..24 {
                    let third = (high - low) / 3.0;
                    if at(low + third).dot(to) < at(high - third).dot(to) { low += third } else { high -= third }
                }
                take(at((low + high) * 0.5));
            }
        }
    }
}

/// The curve of a surface where one of its parameters stands still, if it runs within 1e-6 cm of the
/// points and, between them, of both surfaces.
fn still(s: &Nurbs, points: &[V3], on: &[&Surface; 2]) -> Option<NurbsCurve> {
    let mut last = s.foot(points[points.len() / 2], None);
    let middle = last;
    let mut feet = vec![v2(0.0, 0.0); points.len()];
    let half = points.len() / 2;
    // From the middle to both ends, so that an end on the seam is on the right side of it.
    for i in (half..points.len()).chain((0..half).rev()) {
        if i + 1 == half {
            last = middle;
        }
        let foot = s.foot(points[i], None);
        // At a border that is a point the other parameter means nothing.
        let (u, v) = match s.pole_at(foot.u, foot.v) {
            Some((0, _)) => (foot.u, last.v),
            Some(_) => (last.u, foot.v),
            None => (foot.u, foot.v),
        };
        (last.u, last.v) = (s.unwound(0, u, last.u), s.unwound(1, v, last.v));
        feet[i] = v2(last.u, last.v);
    }
    (0..2).find_map(|dir| {
        let of = |q: &V2, dir: usize| [q.x, q.y][dir];
        let (low, high) = s.range(dir);
        let at = of(&feet[half], dir);
        let snapped = [low, high].into_iter().find(|end| (at - end).abs() < 1e-6 * (high - low)).unwrap_or(at);
        let (low, high) = s.range(1 - dir);
        let end = |q: &V2| of(q, 1 - dir).clamp(low, high);
        let place = |t: f64| if dir == 0 { s.at(snapped, t).p } else { s.at(t, snapped).p };
        if !feet.iter().zip(points).all(|(q, p)| place(end(q)).dist(*p) < 1e-6) {
            return None;
        }
        let between = |w: &[V2]| place((end(&w[0]) + end(&w[1])) * 0.5);
        let others = || on.iter().filter(|o| !o.free().is_some_and(|o| std::ptr::eq(o, s)));
        if !feet.windows(2).all(|w| others().all(|o| o.dist(between(w)).abs() < 1e-6)) {
            return None;
        }
        let (from, to) = (end(&feet[0]), end(&feet[feet.len() - 1]));
        if (to - from).abs() < 1e-9 * (high - low) {
            return None;
        }
        Some(s.iso(dir, snapped, from, to))
    })
}

/// A cubic through exact points in the exact directions, with more of them until it is as near in
/// between.
fn fitted(points: &[V3], on: &[&Surface; 2]) -> Result<NurbsCurve> {
    let along = |p: V3| on[0].normal(p).cross(on[1].normal(p));
    let sign = points.windows(2).map(|w| along(w[0].lerp(w[1], 0.5)).dot(w[1] - w[0])).sum::<f64>().signum();
    // Where the surfaces only touch, their normals say nothing.
    let way = |p: V3, rough: V3| {
        let (along, rough) = (along(p), rough.unit());
        let turned = along.unit().dot(rough);
        // Past such a place they can say the opposite of what they did before.
        let sign = if turned.abs() > 0.5 { turned.signum() } else { sign };
        (along.len() > 1e-5).then(|| along.unit() * sign)
    };
    let n = points.len();
    let mut nodes: Vec<(V3, Option<V3>)> =
        (0..n).map(|i| (points[i], way(points[i], points[(i + 1).min(n - 1)] - points[i.saturating_sub(1)]))).collect();
    // The ways an arc between two of them begins and ends, and its length from its chord and how far it
    // turns. One that is not known is as the other end has it, so there can be a corner there.
    let span = |a: &(V3, Option<V3>), b: &(V3, Option<V3>)| {
        let chord = (b.0 - a.0).unit();
        let mirrored = |d: V3| chord * (2.0 * chord.dot(d)) - d;
        let from = a.1.or(b.1.map(mirrored)).unwrap_or(chord);
        let to = b.1.or(a.1.map(mirrored)).unwrap_or(chord);
        let lean = (from + to).dot(chord) * 0.5;
        (from, to, b.0.dist(a.0) * (1.0 + (1.0 - lean.clamp(0.5, 1.0)) / 3.0))
    };
    let mut same = false;
    for _ in 0..12 {
        same = true;
        let mut next = vec![nodes[0]];
        for w in nodes.windows(2) {
            let (from, to, run) = span(&w[0], &w[1]);
            let middle = (w[0].0 + w[1].0) * 0.5 + (from - to) * (run / 8.0);
            let near = places(settled_between(w[0].0, w[1].0, 0.5, on), on);
            let p = settle_near(middle, on, &near);
            let off = p.dist(middle);
            same &= off <= 5e-8;
            // One that has to go far for it comes out on another piece of what the surfaces share.
            if off > 5e-8 && off < 0.5 * w[0].0.dist(w[1].0) {
                next.push((p, way(p, w[1].0 - w[0].0)));
            }
            next.push(w[1]);
        }
        let done = next.len() == nodes.len();
        nodes = next;
        if done {
            break;
        }
    }
    if !same && on.iter().any(|s| s.free().is_some()) {
        return Err(KernelError::Unsupported("The curve of an edge where two faces barely cross".into()));
    }
    let (mut knots, mut control, mut at) = (vec![0.0; 4], vec![nodes[0].0], 0.0);
    for w in nodes.windows(2) {
        let (from, to, run) = span(&w[0], &w[1]);
        at += run;
        control.extend([w[0].0 + from * (run / 3.0), w[1].0 - to * (run / 3.0), w[1].0]);
        knots.extend([at; 3]);
    }
    knots.push(at);
    Ok(NurbsCurve { degree: 3, knots, weights: vec![1.0; control.len()], points: control })
}

/// Where an edge that is on two surfaces is measured, between two points of it.
pub(crate) fn nodes_between([a, b]: [V3; 2], on: &[&Surface; 2]) -> impl Iterator<Item = V3> {
    rule().t[1..NODES - 1].iter().map(move |t| settle(a.lerp(b, *t), on))
}

/// Adds `∮ G dv` along one facet edge, for each integrand.
#[allow(clippy::too_many_arguments)]
fn edge_integral(
    rule: &Rule,
    chart: &crate::surface::Chart,
    on: &[&Surface],
    nodes: Option<&[V3; NODES]>,
    a: V3,
    b: V3,
    face: &crate::solid::Face,
    base: V3,
    out: &mut Sums,
) {
    let mut uv = [(None, 0.0); NODES];
    for (i, slot) in uv.iter_mut().enumerate() {
        let p = a.lerp(b, rule.t[i]);
        let p = if let Some(nodes) = nodes {
            nodes[i]
        } else if i == 0 || i == NODES - 1 {
            p
        } else if on.len() == 1 && !on[0].is_plane() {
            on[0].project(p)
        } else if on.iter().all(|s| s.is_plane()) {
            p
        } else {
            settle(p, on)
        };
        *slot = chart.uv(p);
    }
    // On the axis the angle means nothing: carry on from the neighbour's.
    let known = uv.iter().find_map(|(u, _)| *u).unwrap_or(0.0);
    let mut last = known;
    let uv = uv.map(|(u, v)| {
        last = u.unwrap_or(last);
        (last, v)
    });
    for i in 0..NODES {
        let dv: f64 = (0..NODES).map(|j| rule.d[i][j] * uv[j].1).sum();
        if dv == 0.0 {
            continue;
        }
        let (u, v) = uv[i];
        let weight = rule.w[i] * dv * u;
        for (x, w) in rule.g {
            let (p, density) = chart.at(u * x, v);
            let k = weight * w * density;
            let q = p - base;
            let n = face.surface.normal(p);
            let through = q.dot(n) * k;
            out.0[0] += k;
            out.0[1] += k * q.x;
            out.0[2] += k * q.y;
            out.0[3] += k * q.z;
            out.0[4] += through / 3.0;
            // The divergence of (x²/2, 0, 0) is x, and so on for y and z.
            out.0[5] += 0.5 * q.x * q.x * n.x * k;
            out.0[6] += 0.5 * q.y * q.y * n.y * k;
            out.0[7] += 0.5 * q.z * q.z * n.z * k;
        }
    }
}

/// A point of the chord between two points of a curve, moved onto that.
fn settled_between(a: V3, b: V3, t: f64, on: &[&Surface; 2]) -> V3 {
    let from = a.lerp(b, t);
    if on.iter().all(|s| s.free().is_none()) {
        return settle(from, on);
    }
    // Where a surface ends at the point it begins at, one of them can be taken for the other end.
    let [p, q] = [a, b].map(|end| settle_near(from, on, &places(end, on)));
    if q.dist(from) < p.dist(from) { q } else { p }
}

/// The point of a curve between two surfaces that is `t` of the way from `a` to `b`. None where they do not
/// quite meet: it would be anywhere.
fn between(a: V3, b: V3, t: f64, on: &[&Surface; 2]) -> Option<V3> {
    let (from, chord) = (a.lerp(b, t), a.dist(b));
    let p = settled_between(a, b, t, on);
    // Two patches that go on in one another are sewn where they are this near.
    let near = if on.iter().any(|s| s.free().is_some()) { WELD } else { 1e-9 };
    (p.dist(from) <= chord && on.iter().all(|s| s.dist(p).abs() < near)).then_some(p)
}

/// The point of a surface furthest along `to`, near `from` where there is a line of them.
fn extreme(surface: &Surface, to: V3, from: V3) -> Option<V3> {
    match *surface {
        Surface::Free(ref s) => {
            let near = s.foot(from, None);
            // Past its borders the surface only goes on for the searches.
            let on = |t: f64, (low, high): (f64, f64)| t > low - 1e-9 && t < high + 1e-9;
            let spot = s.extreme(to, (near.u, near.v)).filter(|spot| on(spot.u, s.range(0)) && on(spot.v, s.range(1)));
            spot.map(|spot| spot.p)
        }
        Surface::Sphere { o, r } => Some(o + to * r),
        Surface::Cylinder { o, axis, r } => {
            let out = to - axis * axis.dot(to);
            (out.len() > 0.999_999).then(|| o + axis * (from - o).dot(axis) + out.unit() * r)
        }
        Surface::Torus { o, axis, major, minor } => {
            let out = to - axis * axis.dot(to);
            // The normal is `to` across the hole as well, where the ring turns back.
            if out.dot(from - o) < -1e-9 {
                return None;
            }
            let ring = if out.len() < 1e-9 { from - o - axis * (from - o).dot(axis) } else { out };
            Some(o + ring.unit() * major + to * minor)
        }
        _ => None,
    }
}

/// How many edges that turn times facets are too many to close up one by one: that takes some tenths of a second.
const LARGE: usize = 1 << 18;

/// The solid with every point in its exact place. Where surfaces meet at a small angle, facets can
/// leave a sliver that the exact faces do not have. Its corners pass one another on the way to their
/// places and turn it inside out, so each edge that is turned round by that becomes one point.
pub(crate) fn settled(solid: &Solid) -> Solid {
    settled_by(solid, LARGE)
}

/// The same, with what counts as too many.
pub(crate) fn settled_by(solid: &Solid, large: usize) -> Solid {
    let mut out = solid.clone();
    let mut exact = settled_points(&out);
    let free_form = on_free_form(solid);
    let of_free_form = |a: u32, b: u32| [a, b].iter().any(|v| free_form.get(*v as usize) == Some(&true));
    let mut closed = false;
    for _ in 0..8 {
        let turned = turned(&out, &exact, of_free_form);
        if turned.is_empty() {
            break;
        }
        // Each takes as long as all of them, so in a large solid those that can go together do.
        let large = turned.len() * out.facets.len() > large;
        let most = if large { closable(&out, &turned) } else { Vec::new() };
        let mut off = strays(&out, &out.facets, &exact);
        let mut try_one = |edges: &[(u32, u32)]| {
            let Some(mut next) = closed_up(&out, edges) else { return false };
            for &(a, b) in edges.iter().filter(|(a, b)| of_free_form(*a, *b)) {
                // The first has the right place. From where the facets have it, it can come to another one.
                (next.points[a as usize], next.points[b as usize]) = (exact[a as usize], exact[a as usize]);
            }
            let places = settled_points(&next);
            let strayed = strays(&next, &next.facets, &places);
            // Not all surfaces that would meet in the one point then have a point in common.
            // Or a body is all sliver, and nothing would be left of it.
            let placed = Solid { points: places.clone(), ..next.clone() };
            if strayed > off.max(1e-9) || placed.facet_volume() <= 0.0 || next.lumps().len() != out.lumps().len() {
                return false;
            }
            // Two facets that come to have the same corners can be cut into triangles along the same line.
            let before = || Solid { points: exact.clone(), ..out.clone() };
            if !closes(&placed.triangles()) && closes(&before().triangles()) {
                return false;
            }
            (out, exact, off, closed) = (next, places, strayed, true);
            true
        };
        if try_one(&turned) {
            continue;
        }
        let mut in_halves = |edges: &[(u32, u32)]| {
            let (mut any, mut left) = (false, vec![edges]);
            while let Some(edges) = left.pop().filter(|edges| !edges.is_empty()) {
                if try_one(edges) {
                    any = true;
                } else if edges.len() > 1 {
                    let (first, second) = edges.split_at(edges.len() / 2);
                    left.extend([second, first]);
                }
            }
            any
        };
        let any = if large {
            in_halves(&most) || in_halves(&turned)
        } else {
            turned.iter().filter(|edge| try_one(&[**edge])).count() > 0
        };
        if !any {
            break;
        }
    }
    out.points = exact;
    if closed {
        // The points that were closed up are in no facet any more. The faces keep their numbers.
        let mut ids = vec![u32::MAX; out.points.len()];
        let mut points = Vec::with_capacity(out.points.len());
        for v in out.facets.iter_mut().flat_map(|f| f.loops.iter_mut().flatten()) {
            let id = &mut ids[*v as usize];
            if *id == u32::MAX {
                *id = points.len() as u32;
                points.push(out.points[*v as usize]);
            }
            *v = *id;
        }
        out.points = points;
    }
    out
}

/// How many faces are frayed or lost, and edges turned back, with the edges that turn `closed` up. An edge
/// that went on past its end can leave a face with no width there, where that cannot be done. And a narrow face
/// can go with its edges.
pub(crate) fn flaws_left(solid: &Solid, closed: &Solid, goes_on: impl Fn(&Surface, &Surface) -> bool) -> usize {
    let faces = |solid: &Solid| connected_faces(solid, &seams(solid)).1;
    faces(closed).abs_diff(faces(solid)) + flaws(closed, &closed.points, goes_on)
}

/// How many faces are frayed and edges turned back.
pub(crate) fn flaws(solid: &Solid, exact: &[V3], goes_on: impl Fn(&Surface, &Surface) -> bool) -> usize {
    turned_back(solid, solid.facets.iter(), exact).len() + frayed(solid, exact, goes_on)
}

/// A point where an edge turns round and goes back the way it came, and the nearer of the two beside it.
pub(crate) struct Reversal {
    at: u32,
    to: u32,
    /// Whether that is all the way back.
    all: bool,
    /// Whether its faces are clearly not along each other there.
    steep: bool,
}

/// The sides between facets of two faces, and which faces those are.
pub(crate) fn sides_of_edges<'a>(
    solid: &Solid,
    facets: impl Iterator<Item = &'a Facet> + Clone,
) -> Vec<((u32, u32), [u32; 2])> {
    // Only points that are in facets of more than one face can be on an edge. Those are few.
    let mut face_at = vec![(u32::MAX, false); solid.points.len()];
    for facet in facets.clone() {
        for &v in facet.loops.iter().flatten() {
            let (first, more) = &mut face_at[v as usize];
            *more |= *first != u32::MAX && *first != facet.face;
            *first = facet.face;
        }
    }
    let on_edge = |(a, b): &(u32, u32)| face_at[*a as usize].1 && face_at[*b as usize].1;
    let sides = || facets.clone().flat_map(|f| edges_of(&f.loops).filter(on_edge).map(|side| (side, f.face)));
    let down: FxMap<(u32, u32), u32> = sides().filter(|((a, b), _)| a > b).collect();
    let across = |((a, b), face)| Some(((a, b), [face, *down.get(&(b, a)).filter(|other| **other != face)?]));
    sides().filter(|((a, b), _)| a < b).filter_map(across).collect()
}

/// Where an edge between some of the facets goes back. It went on past where it ends, or has too few points for
/// how it bends, or two are the wrong way about. Where its faces touch, as those of two equal rods that cross, an
/// edge can turn so.
pub(crate) fn turned_back<'a>(
    solid: &Solid,
    facets: impl Iterator<Item = &'a Facet> + Clone,
    exact: &[V3],
) -> Vec<Reversal> {
    // From each point of an edge to the points before and after. Those between flat faces are straight.
    let mut ways: FxMap<((u32, u32), u32), Vec<u32>> = FxMap::default();
    for ((a, b), [face, other]) in sides_of_edges(solid, facets) {
        let flat = [face, other].iter().all(|&f| solid.faces[f as usize].surface.is_plane());
        // Closer to one another than this they can stand for one.
        if !flat && exact[a as usize].dist(exact[b as usize]) > 4.0 * WELD {
            for (v, to) in [(a, b), (b, a)] {
                ways.entry((edge_key(face, other), v)).or_default().push(to);
            }
        }
    }
    let mut out = Vec::new();
    for (&((face, other), v), to) in &ways {
        let &[one, two] = &to[..] else { continue };
        let p = exact[v as usize];
        let ways = [one, two].map(|to| exact[to as usize] - p);
        let along = ways[0].unit().dot(ways[1].unit());
        let [f, g] = [face, other].map(|f| &solid.faces[f as usize].surface);
        if along > 0.0 && !touch([f, g], p, ways[0].len().max(ways[1].len())) {
            let to = if ways[0].len() < ways[1].len() { one } else { two };
            let steep = f.normal(p).cross(g.normal(p)).len() > 0.1;
            out.push(Reversal { at: v, to, all: along > 0.9, steep });
        }
    }
    out
}

/// The sides of facets that an edge goes back along for a bit, as their ends are the wrong way about on it or it
/// went on past its end. Only where its faces are almost along each other it can be as sharp as that itself.
fn zigzags(solid: &Solid, exact: &[V3]) -> Vec<(u32, u32)> {
    let back = turned_back(solid, solid.facets.iter(), exact).into_iter().filter(|back| back.all);
    let back: BTreeMap<(u32, u32), bool> = back.map(|back| ((back.at, back.to), back.steep)).collect();
    let is_wrong = |(v, to): (u32, u32), steep: bool| steep || back.contains_key(&(to, v));
    let sides = back.iter().filter(|(side, steep)| is_wrong(**side, **steep)).map(|((v, to), _)| edge_key(*v, *to));
    sides.collect::<BTreeSet<_>>().into_iter().collect()
}

/// The edges that run the other way once their ends are in their places. Facets stand beside a free-form
/// face, so there points often pass one another, also a tip. There it is the edges whose ends have one place,
/// and what goes out from a place between two faces and straight back to it. No curve goes along those.
fn turned(solid: &Solid, exact: &[V3], of_free_form: impl Fn(u32, u32) -> bool) -> Vec<(u32, u32)> {
    let sides = solid.facets.iter().flat_map(|f| edges_of(&f.loops)).filter(|(a, b)| a < b);
    let along = |points: &[V3], a: u32, b: u32| points[b as usize] - points[a as usize];
    let gone = |a: u32, b: u32| along(&solid.points, a, b).dot(along(exact, a, b)) < 0.0;
    let mut out: Vec<_> = sides.filter(|&(a, b)| !of_free_form(a, b) && gone(a, b)).collect();
    let back = zigzags(solid, exact);
    out.extend(back.into_iter().filter(|&(a, b)| !of_free_form(a, b) && !gone(a, b)));
    let twins = twins(solid, exact, of_free_form);
    if twins.is_empty() {
        return out;
    }
    let sides = solid.facets.iter().flat_map(|f| edges_of(&f.loops).map(|side| (side, f.face)));
    let face_at: FxMap<(u32, u32), u32> = sides.collect();
    // Along the border of one face with another.
    let mut next: FxMap<u32, Vec<(u32, [u32; 2])>> = FxMap::default();
    for (&(a, b), &face) in &face_at {
        if let Some(&beyond) = face_at.get(&(b, a)).filter(|beyond| **beyond != face) {
            next.entry(a).or_default().push((b, [face, beyond]));
        }
    }
    for (a, c) in twins {
        if face_at.contains_key(&(a, c)) {
            out.push((a, c));
            continue;
        }
        for &(b, between) in next.get(&a).into_iter().flatten() {
            let mut way = vec![a, b];
            while way.len() < 5 && way[way.len() - 1] != c {
                let on = next.get(&way[way.len() - 1]).into_iter().flatten().find(|(_, faces)| *faces == between);
                let Some((b, _)) = on else { break };
                way.push(*b);
            }
            // One that goes round something is an edge.
            let steps = || way.windows(2).map(|w| (along(exact, a, w[0]), along(exact, a, w[1])));
            let round = steps().fold(V3::ZERO, |sum, (p, q)| sum + p.cross(q)).len();
            if way[way.len() - 1] == c && round < 1e-2 * steps().map(|(p, q)| p.dist(q)).sum::<f64>().powi(2) {
                out.extend(way[1..].iter().map(|&b| (a, b)));
            }
        }
    }
    out
}

/// Points on free-form faces that have one place.
fn twins(solid: &Solid, exact: &[V3], of_free_form: impl Fn(u32, u32) -> bool) -> Vec<(u32, u32)> {
    let mut pool = Pool::default();
    let mut there: FxMap<u32, Vec<u32>> = FxMap::default();
    let mut out = Vec::new();
    for v in (0..solid.points.len() as u32).filter(|&v| of_free_form(v, v)) {
        let list = there.entry(pool.add(exact[v as usize])).or_default();
        out.extend(list.iter().filter(|&&a| exact[a as usize].dist(exact[v as usize]) < 1e-9).map(|&a| (a, v)));
        list.push(v);
    }
    out
}

/// Which points are on a free-form face. Empty if there is none.
fn on_free_form(solid: &Solid) -> Vec<bool> {
    let free: Vec<bool> = solid.faces.iter().map(|f| f.surface.free().is_some()).collect();
    if !free.contains(&true) {
        return Vec::new();
    }
    let mut out = vec![false; solid.points.len()];
    for facet in solid.facets.iter().filter(|f| free[f.face as usize]) {
        facet.loops.iter().flatten().for_each(|&v| out[v as usize] = true);
    }
    out
}

/// The solid with each of these edges made one point. None if it does not close then, or if an outline
/// comes to that point twice.
fn closed_up(solid: &Solid, edges: &[(u32, u32)]) -> Option<Solid> {
    let mut sets = Sets::new(solid.points.len());
    edges.iter().for_each(|&(a, b)| sets.join(a, b));
    let mut out = Solid { points: solid.points.clone(), facets: Vec::new(), faces: solid.faces.clone() };
    let mut seen: Vec<u32> = Vec::new();
    for facet in &solid.facets {
        let loops = facet.loops.iter().map(|l| ring(l.iter().map(|&v| sets.find(v)))).filter(|l| l.len() > 2);
        let loops: Vec<Vec<u32>> = loops.collect();
        for l in &loops {
            seen.clear();
            seen.extend_from_slice(l);
            seen.sort_unstable();
            if seen.windows(2).any(|w| w[0] == w[1]) {
                return None;
            }
        }
        if !loops.is_empty() {
            out.facets.push(Facet { loops, ..facet.clone() });
        }
    }
    (out.facets.len() > 3 && out.check().is_ok()).then_some(out)
}

/// Those of the edges that can be closed up together: no facet comes to a point twice, and no edge gets more
/// than two facets.
fn closable(solid: &Solid, edges: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut edges = edges.to_vec();
    loop {
        let mut sets = Sets::new(solid.points.len());
        edges.iter().for_each(|&(a, b)| sets.join(a, b));
        let mut pinched: FxMap<u32, ()> = FxMap::default();
        let mut sides: FxMap<(u32, u32), u32> = FxMap::default();
        for facet in &solid.facets {
            let loops = facet.loops.iter().map(|l| ring(l.iter().map(|&v| sets.find(v)))).filter(|l| l.len() > 2);
            let loops: Vec<Vec<u32>> = loops.collect();
            for l in &loops {
                let mut seen = l.clone();
                seen.sort_unstable();
                pinched.extend(seen.windows(2).filter(|w| w[0] == w[1]).map(|w| (w[0], ())));
            }
            edges_of(&loops).for_each(|(a, b)| *sides.entry(edge_key(a, b)).or_default() += 1);
        }
        let crowded = sides.into_iter().filter(|(_, count)| *count > 2);
        pinched.extend(crowded.flat_map(|((a, b), _)| [(a, ()), (b, ())]));
        let before = edges.len();
        edges.retain(|(a, _)| !pinched.contains_key(&sets.find(*a)));
        if edges.len() == before {
            return edges;
        }
    }
}

/// How far a point of some facets is from the surfaces it should be on, at most.
pub(crate) fn strays<'a>(solid: &Solid, facets: impl IntoIterator<Item = &'a Facet>, exact: &[V3]) -> f64 {
    let points = facets.into_iter().flat_map(|f| f.loops.iter().flatten().map(move |&v| (f.face, v)));
    points.map(|(f, v)| solid.faces[f as usize].surface.dist(exact[v as usize]).abs()).fold(0.0, f64::max)
}

/// Every point, moved onto all the surfaces that meet there.
pub(crate) fn settled_points(solid: &Solid) -> Vec<V3> {
    settled_within(solid, reach(solid))
}

/// Facets are never further out than their chord height.
fn reach(solid: &Solid) -> f64 {
    0.05 * solid.facets.len().min(20) as f64
}

/// Those of some of its facets, which has no free-form ones. The others stay where they are.
pub(crate) fn settled_near(solid: &Solid, facets: &[&Facet]) -> Vec<V3> {
    let mut at: Vec<(u32, u32)> = facets.iter().flat_map(|f| f.loops.iter().flatten().map(|&v| (v, f.face))).collect();
    at.sort_unstable();
    at.dedup();
    let (far, mut out) = (reach(solid), solid.points.clone());
    let mut surfaces = Vec::new();
    for around in at.chunk_by(|a, b| a.0 == b.0) {
        let p = &mut out[around[0].0 as usize];
        surfaces.clear();
        surfaces.extend(around.iter().map(|(_, f)| &solid.faces[*f as usize].surface));
        let q = settle(*p, &surfaces);
        if q.dist(*p) < far {
            *p = q;
        }
    }
    out
}

/// The same, with how far a point may move at most.
pub(crate) fn settled_within(solid: &Solid, far: f64) -> Vec<V3> {
    // The first faces at each point, how many those are, and the others at the few that have more.
    let mut at = vec![([(0, v2(0.0, 0.0)); 3], 0); solid.points.len()];
    let mut more: FxMap<u32, Vec<(u32, V2)>> = FxMap::default();
    for facet in &solid.facets {
        let own = (facet.face, facet.at);
        let is_own = |(face, _): &(u32, V2)| *face == facet.face;
        for &v in facet.loops.iter().flatten() {
            let (first, count) = &mut at[v as usize];
            if first[..*count].iter().any(is_own) {
                continue;
            }
            if *count < first.len() {
                first[*count] = own;
                *count += 1;
            } else {
                let list = more.entry(v).or_default();
                if !list.iter().any(is_own) {
                    list.push(own);
                }
            }
        }
    }
    // On a seam a point is on both ends of its surface.
    let mut seamed: FxMap<u32, (u32, V2)> = FxMap::default();
    let seams = seams(solid);
    for facet in solid.facets.iter().filter(|_| !seams.is_empty()) {
        for (a, b) in edges_of(&facet.loops).filter(|(a, b)| seams.contains_key(&edge_key(*a, *b))) {
            seamed.extend([a, b].map(|v| (v, (facet.face, facet.at))));
        }
    }
    let (mut surfaces, mut near) = (Vec::new(), Vec::new());
    let mut out = solid.points.clone();
    for (v, (p, (first, count))) in (0..).zip(out.iter_mut().zip(&at)) {
        surfaces.clear();
        near.clear();
        let others = more.get(&v).into_iter().flatten();
        for (f, at) in first[..*count].iter().chain(others).chain(seamed.get(&v)) {
            surfaces.push(&solid.faces[*f as usize].surface);
            near.push(Some((at.x, at.y)));
        }
        if surfaces.iter().zip(&near).any(|(s, near)| off(s, *near, *p) > 1e-12) {
            let q = settle_near(*p, &surfaces, &near);
            if q.dist(*p) < far {
                *p = q;
            }
        }
    }
    out
}

/// How many faces are nowhere further from the one beside it than points that are one, or inside out once their
/// points are in their places. Facets that are too large for a narrow face give this, and where two solids only
/// touch, small ones do. But beside a face that it goes on in, as at a fillet, a face can be wider than it looks.
fn frayed(solid: &Solid, exact: &[V3], goes_on: impl Fn(&Surface, &Surface) -> bool) -> usize {
    let (face_of, count) = connected_faces(solid, &seams(solid));
    let mut side: FxMap<(u32, u32), usize> = with_room(solid.sides());
    for (i, facet) in solid.facets.iter().enumerate() {
        side.extend(edges_of(&facet.loops).map(|edge| (edge, i)));
    }
    let mut facets: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut beside: Vec<Vec<u32>> = vec![Vec::new(); count];
    for (i, facet) in solid.facets.iter().enumerate() {
        let own = face_of[i] as usize;
        facets[own].push(i);
        for j in edges_of(&facet.loops).filter_map(|(a, b)| side.get(&(b, a))) {
            let source = solid.facets[*j].face;
            // Faces of one surface that are kept apart are beside one another all along.
            let same =
                || solid.faces[source as usize].surface.same(&solid.faces[facet.face as usize].surface).is_some();
            if face_of[*j] as usize != own && !beside[own].contains(&source) && !same() {
                beside[own].push(source);
            }
        }
    }
    let surface = |face: u32| &solid.faces[face as usize].surface;
    let on = |i: &usize, g: u32| is_on(solid, &solid.facets[*i], exact, surface(g));
    let area = |i: &usize| turned_area(&solid.facets[*i], exact);
    let is_frayed = |(own, beside): &(&Vec<usize>, &Vec<u32>)| {
        own.iter().map(area).sum::<f64>() <= 0.0
            || beside
                .iter()
                .any(|&g| own.iter().all(|i| on(i, g)) && !goes_on(surface(solid.facets[own[0]].face), surface(g)))
    };
    facets.iter().zip(&beside).filter(is_frayed).count()
}

/// Whether the part of a face that a facet stands for is on another surface as well.
pub(crate) fn is_on(solid: &Solid, facet: &Facet, exact: &[V3], other: &Surface) -> bool {
    let points = || facet.loops[0].iter().map(|&v| exact[v as usize]);
    let near = |p: V3, room: f64| other.dist(p).abs() < room;
    points().all(|p| near(p, WELD)) && {
        let middle = points().fold(V3::ZERO, |sum, p| sum + p) * (1.0 / facet.loops[0].len() as f64);
        let on = solid.faces[facet.face as usize].surface.project(middle);
        // Between points of a curve a face is beside that by as much as the curve is beside its chords.
        near(on, WELD.max(on.dist(middle)))
    }
}

/// Twice the area of a facet with its points in other places, or less than nothing if that turns it inside out.
pub(crate) fn turned_area(facet: &Facet, exact: &[V3]) -> f64 {
    facet.twice_area(exact).dot(facet.flat.n)
}

/// Numbers the connected parts of each face. As in Fusion a seam keeps two parts apart: a face that lies
/// across it is one only if it goes on all the way round to the other side.
fn connected_faces(solid: &Solid, seams: &Seams) -> (Vec<u32>, usize) {
    let mut sets = Sets::new(solid.facets.len());
    let mut side: FxMap<(u32, u32), u32> = with_room(solid.sides());
    for (i, facet) in solid.facets.iter().enumerate() {
        for (a, b) in edges_of(&facet.loops) {
            side.insert((a, b), i as u32);
        }
    }
    for (i, facet) in solid.facets.iter().enumerate() {
        for (a, b) in edges_of(&facet.loops) {
            if let Some(&j) = side.get(&(b, a))
                && solid.facets[j as usize].face == facet.face
                && !seams.contains_key(&edge_key(a, b))
            {
                sets.join(i as u32, j);
            }
        }
    }
    let mut ids: FxMap<u32, u32> = FxMap::default();
    let numbers = (0..solid.facets.len() as u32)
        .map(|i| {
            let next = ids.len() as u32;
            *ids.entry(sets.find(i)).or_insert(next)
        })
        .collect();
    (numbers, ids.len())
}

/// Each directed side of a facet that is part of an edge: which, and whether it goes along it.
type Parts = FxMap<(u32, u32), (u32, bool)>;

/// Whether the edge through `at` of a side with an end runs counter-clockwise round that, if the side says so.
fn turns_left(side: &Face, end: &Face, at: V3) -> Option<bool> {
    let ((flat, left), &Surface::Plane { o, .. }) = (side.settled?, &end.surface) else { return None };
    let back = side.back.as_ref().filter(|back| back.is_end(at));
    flat.is_level(&Flat::through(o, end.normal(o))).then(|| back.map_or(left, |back| back.left))
}

impl Solid {
    /// Whether an edge runs another way than the ranks say because that is settled.
    pub fn runs_otherwise(&self) -> bool {
        let face = |facet: &Facet| &self.faces[facet.face as usize];
        let mut sides: FxMap<(u32, u32), &Face> = FxMap::default();
        for facet in self.facets.iter().filter(|f| face(f).settled.is_some()) {
            sides.extend(edges_of(&facet.loops).map(|(a, b)| ((b, a), face(facet))));
        }
        let otherwise = |end: &Face, (a, b): (u32, u32)| {
            let Some(side) = sides.get(&(a, b)) else { return false };
            let at = (self.points[a as usize] + self.points[b as usize]) * 0.5;
            turns_left(side, end, at).is_some_and(|left| (end.rank < side.rank) == left || end.rank == side.rank)
        };
        self.facets.iter().any(|end| edges_of(&end.loops).any(|edge| otherwise(face(end), edge)))
    }
}

/// The edges, the vertices, and if there are seams what the edges are made of.
fn trace_edges(solid: &Solid, face_of: &[u32], faces: &[BrepFace], seams: &Seams) -> (Vec<Edge>, Vec<V3>, Parts) {
    // Border segments, each directed with its face on the left and the other face noted.
    let mut left: FxMap<(u32, u32), u32> = with_room(solid.sides());
    for (i, facet) in solid.facets.iter().enumerate() {
        for edge in edges_of(&facet.loops) {
            left.insert(edge, face_of[i]);
        }
    }
    let mut border: Vec<(u32, u32, [u32; 2])> = left
        .iter()
        .filter_map(|(&(a, b), &f)| {
            let g = *left.get(&(b, a))?;
            let [one, two] = [f, g].map(|f| &solid.faces[faces[f as usize].source as usize]);
            // The way it is settled for, or else by the ranks.
            let at = (solid.points[a as usize] + solid.points[b as usize]) * 0.5;
            let runs = match (turns_left(one, two, at), turns_left(two, one, at)) {
                (Some(left), _) => !left,
                (_, Some(left)) => left,
                _ => (two.rank, f) < (one.rank, g),
            };
            (f != g && runs && !seams.contains_key(&edge_key(a, b))).then_some((a, b, [f, g]))
        })
        .collect();
    // A seam runs the way of the parameter along it.
    border.extend(seams.keys().filter_map(|&(a, b)| {
        let (f, g) = (*left.get(&(a, b))?, *left.get(&(b, a))?);
        let s = solid.faces[faces[f as usize].source as usize].surface.free()?;
        let [p, q] = [a, b].map(|v| s.foot(solid.points[v as usize], None));
        let on = usize::from(s.closed()[0] && (!s.closed()[1] || (p.v - q.v).abs() > (p.u - q.u).abs()));
        let rises = [q.u - p.u, q.v - p.v][on] > 0.0;
        Some(if rises { (a, b, [f, g]) } else { (b, a, [g, f]) })
    }));
    border.sort_unstable();
    let mut around: FxMap<u32, Vec<u32>> = FxMap::default();
    for (i, &(a, b, _)) in border.iter().enumerate() {
        around.entry(a).or_default().push(i as u32);
        around.entry(b).or_default().push(i as u32);
    }
    let corner = |v: u32| {
        let list = &around[&v];
        let halved = |f: &u32| {
            let halves = &solid.faces[faces[*f as usize].source as usize].halves;
            halves.iter().any(|p| p.dist(solid.points[v as usize]) < 1e-6)
        };
        // Where a border is a point, an edge ends on both sides of it.
        let tip = |f: &u32| {
            solid.faces[faces[*f as usize].source as usize].surface.free().is_some_and(|s| {
                let mut poles = SIDES.into_iter().filter(|side| s.is_pole(*side));
                poles.any(|side| s.on_side(side, s.range(1 - side.0).0).p.dist(solid.points[v as usize]) < 1e-6)
            })
        };
        // Two surfaces that are level in a point can cross along two lines there, and an edge goes from one
        // to the other.
        let bent = |pair: [u32; 2]| {
            let [one, two] = pair.map(|f| &solid.faces[faces[f as usize].source as usize].surface);
            let at = solid.points[v as usize];
            let [d, e] = [list[0], list[1]].map(|i| {
                let (a, b, _) = border[i as usize];
                let next = if a == v { b } else { a };
                (solid.points[next as usize] - at).unit()
            });
            (one.free().is_some() || two.free().is_some())
                && d.dot(e).abs() < 0.9
                && one.normal(at).cross(two.normal(at)).len() < 1e-5
        };
        list.len() != 2
            || border[list[0] as usize].2 != border[list[1] as usize].2
            || border[list[0] as usize].2.iter().all(halved)
            || border[list[0] as usize].2.iter().any(tip)
            || bent(border[list[0] as usize].2)
    };
    let mut used = vec![false; border.len()];
    let mut vertices: Vec<V3> = Vec::new();
    let mut vertex_ids: FxMap<u32, u32> = FxMap::default();
    let mut vertex = |v: u32, vertices: &mut Vec<V3>| {
        *vertex_ids.entry(v).or_insert_with(|| {
            vertices.push(solid.points[v as usize]);
            vertices.len() as u32 - 1
        })
    };
    let mut edges: Vec<Edge> = Vec::new();
    let mut parts = Parts::default();
    let mut walk = |start: usize, used: &mut Vec<bool>, vertices: &mut Vec<V3>| {
        let (a, b, pair) = border[start];
        used[start] = true;
        let mut chain = vec![a, b];
        loop {
            let at = chain[chain.len() - 1];
            if at == a || corner(at) {
                break;
            }
            let Some(&next) = around[&at].iter().find(|&&i| !used[i as usize]) else { break };
            used[next as usize] = true;
            let (p, q, _) = border[next as usize];
            chain.push(if p == at { q } else { p });
        }
        let ends = [vertex(a, vertices), vertex(chain[chain.len() - 1], vertices)];
        let [one, two] = pair.map(|f| &solid.faces[faces[f as usize].source as usize]);
        let points = chain.iter().map(|&v| solid.points[v as usize]).collect();
        let edge = describe(points, pair, ends, [&one.surface, &two.surface]);
        let run = if one.run == V3::ZERO { two.run } else { one.run };
        let against = one.rank == two.rank && edge.heads().dot(run) < -1e-9;
        if !seams.is_empty() {
            for w in chain.windows(2) {
                let e = edges.len() as u32;
                parts.extend([((w[0], w[1]), (e, !against)), ((w[1], w[0]), (e, against))]);
            }
        }
        edges.push(if against { edge.reversed() } else { edge });
    };
    // Edges that end at corners first, from the end that runs forwards; what is left is closed.
    for i in 0..border.len() {
        if !used[i] && corner(border[i].0) {
            walk(i, &mut used, &mut vertices);
        }
    }
    for i in 0..border.len() {
        if !used[i] {
            walk(i, &mut used, &mut vertices);
        }
    }
    (edges, vertices, parts)
}

/// Finds out what curve an edge is from where it runs.
fn describe(points: Vec<V3>, faces: [u32; 2], vertices: [u32; 2], surfaces: [&Surface; 2]) -> Edge {
    let bounded = surfaces.iter().any(|s| s.free().is_some());
    let points = if bounded { onward(points, surfaces) } else { points };
    let n = points.len();
    let (first, last) = (points[0], points[n - 1]);
    let closed = vertices[0] == vertices[1];
    let within = |s: &Nurbs| {
        let at = s.foot(points[n / 2], None);
        let ends = |side: Side| ([at.u, at.v][side.0] - s.end(side)).abs() < 1e-6;
        !s.degree().contains(&1) && !SIDES.into_iter().any(ends)
    };
    let inside = surfaces.iter().filter_map(|s| s.free()).any(within);
    let done = |curve: EdgeCurve, length: f64, points: Vec<V3>| Edge { faces, curve, points, vertices, length, inside };
    // All the way round: a short piece of many another curve is as close to a circle or an ellipse.
    // A free-form surface ends somewhere, so there it is asked closely along the edge itself.
    let whole = |frame: &Frame, major: f64, minor: f64, (start, sweep): (f64, f64)| {
        let (start, sweep, near) = if bounded { (start, sweep, 5e-7) } else { (0.0, TAU, 1e-7 * major.max(1.0)) };
        let steps = if bounded { 24 } else { 12 };
        (0..steps).map(|i| (start + sweep * i as f64 / steps as f64).sin_cos()).all(|(sin, cos)| {
            let s = frame.at(v2(major * cos, minor * sin));
            surfaces.iter().all(|surface| surface.has(s, near))
        })
    };
    let room = |r: f64| if bounded { 5e-7 } else { 1e-6 * r.max(1.0) };
    // Where points start on a circle, or on an ellipse whose y is `scale` too short, and how far they
    // go round: all the way if they close. None if they only go out and back again.
    let sweep = |points: &[V3], frame: &Frame, scale: f64| {
        let angle = |s: V3| {
            let l = frame.local(s);
            (l.y * scale).atan2(l.x)
        };
        let steps = points.windows(2).map(|w| {
            let step = angle(w[1]) - angle(w[0]);
            step - (step / TAU).round() * TAU
        });
        let total: f64 = steps.sum();
        if closed {
            return Some((angle(points[0]), TAU.copysign(total)));
        }
        (total.abs() * points[0].dist(frame.o) > 1e-6).then(|| (angle(points[0]), total))
    };
    let circle = |c: V3, z: V3, r: f64, start: f64, sweep: f64, x: V3| {
        let (z, start) = if sweep < 0.0 { (-z, -start) } else { (z, start) };
        (EdgeCurve::Circle { frame: Frame::new(c, z, x), r, start, sweep: sweep.abs() }, r * sweep.abs())
    };
    let off = |s: &V3, c: V3, z: V3, r: f64| (*s - c).dot(z).hypot((*s - c - z * (*s - c).dot(z)).len() - r);

    for (c, z, r) in circles_shared(surfaces) {
        let frame = Frame::new(c, z, if closed { first - c } else { z.any_perpendicular() });
        // Points where surfaces cross are exact. Where they touch, a point can be on both and this far
        // off the line they touch along.
        let l = frame.local(points[n / 2]);
        let on = c + frame.dir(v3(l.x, l.y, 0.0)).unit() * r;
        let touch = surfaces[0].normal(on).cross(surfaces[1].normal(on)).len() < 1e-5;
        let room = if touch { 1e-3 * r.max(1.0) } else { room(r) };
        if points.iter().all(|s| off(s, c, z, r) < room)
            && let Some((start, sweep)) = sweep(&points, &frame, 1.0)
            && whole(&frame, r, r, (start, sweep))
        {
            let (curve, length) = circle(c, z, r, start, sweep, frame.x);
            return done(curve, length, points);
        }
    }

    let d = (last - first).unit();
    let off_line = |p: V3| {
        let q = p - first;
        (q - d * d.dot(q)).len()
    };
    if !closed && points.iter().all(|&p| off_line(p) < 1e-8) && {
        let mid = settled_between(points[0], points[1], 0.5, &surfaces);
        off_line(mid) < 1e-8
    } {
        return done(EdgeCurve::Line, first.dist(last), points);
    }
    // More points where there are few, all exact.
    let mut dense = Vec::with_capacity(n * 2);
    let mut stretched = 0.0;
    for w in points.windows(2) {
        let middle = between(w[0], w[1], 0.5, &surfaces);
        dense.push(w[0]);
        dense.extend(middle);
        if bounded {
            stretched += stretch(w[0], middle, w[1], &surfaces, 8);
        }
    }
    dense.push(last);
    let (p, q, r) = (dense[0], dense[dense.len() / 3], dense[2 * dense.len() / 3]);
    let across = (q - p).cross(r - p);
    let normal = (across.len() > 1e-14).then(|| across.unit());

    // Another circle, such as one that lies slantwise on a torus.
    if let Some(z) = normal {
        let (u, v) = (q - p, r - p);
        let c = p + (across.cross(u) * v.dot(v) + v.cross(across) * u.dot(u)) * (0.5 / across.dot(across));
        let r = c.dist(p);
        let frame = Frame::new(c, z, p - c);
        if dense.iter().all(|s| off(s, c, z, r) < room(r))
            && let Some((start, sweep)) = sweep(&dense, &frame, 1.0)
            && whole(&frame, r, r, (start, sweep))
        {
            let (curve, length) = circle(c, z, r, start, sweep, frame.x);
            return done(curve, length, points);
        }
    }

    // A plane cuts a cylinder in an ellipse centred on the axis. So do two cylinders each other, if
    // they are as wide and their axes meet.
    let normals = match surfaces {
        [Surface::Plane { n, .. }, _] | [_, Surface::Plane { n, .. }] => vec![*n],
        [Surface::Cylinder { axis, .. }, Surface::Cylinder { axis: other, .. }] => vec![*axis + *other, *axis - *other],
        _ => normal.into_iter().collect(),
    };
    let cylinder = surfaces.iter().find_map(|s| match **s {
        Surface::Cylinder { o, axis, r } => Some((o, axis, r)),
        _ => None,
    });
    for (z, (o, axis, minor)) in
        normals.into_iter().filter(|z| z.len() > 1e-6).map(V3::unit).zip(cylinder.into_iter().cycle())
    {
        let slope = axis.dot(z);
        if slope.abs() < 1e-6 {
            continue;
        }
        let centre = o + axis * ((p - o).dot(z) / slope);
        let major = minor / slope.abs();
        let frame = Frame::new(centre, z, axis);
        let on = |s: &V3| {
            let l = frame.local(*s);
            l.z.abs() < 1e-6 * major.max(1.0) && ((l.x / major).hypot(l.y / minor) - 1.0).abs() < 1e-6
        };
        if dense.iter().all(on)
            && let Some((start, sweep)) = sweep(&dense, &frame, major / minor)
            && whole(&frame, major, minor, (start, sweep))
        {
            let (z, start) = if sweep < 0.0 { (-z, -start) } else { (z, start) };
            let frame = Frame::new(centre, z, frame.x);
            return done(EdgeCurve::Ellipse { frame, major, minor, start, sweep: sweep.abs() }, richer(&dense), points);
        }
    }
    let length = if bounded { stretched } else { richer(&dense) };
    done(EdgeCurve::Free, length, dense)
}

/// Points along an edge without those that are as good as on another, and those that go back. Where a
/// cut crosses facets close to their corners, points can come to their exact places in another order.
/// Which way is on, the surfaces say: at the ends of a thin ring the points turn as sharply as that. Two
/// patches that go on in one another say it by the parameter along their border.
fn onward(points: Vec<V3>, surfaces: [&Surface; 2]) -> Vec<V3> {
    let ways: Vec<V3> = points.iter().map(|&p| surfaces[0].normal(p).cross(surfaces[1].normal(p))).collect();
    // Faces that go on in one another have the same normals, which say nothing. At an end that is a tip
    // each can have its own.
    let inner = if ways.len() > 2 { &ways[1..ways.len() - 1] } else { &ways[..] };
    let smooth = inner.iter().all(|way| way.len() < 1e-5);
    let runs = if smooth { surfaces.iter().find_map(|s| along_a_line(s.free()?, &points)) } else { None };
    let along = |i: usize, j: usize| match &runs {
        Some(runs) => runs[j] - runs[i],
        None if smooth => 0.0,
        None => (points[j] - points[i]).dot(ways[i] + ways[j]),
    };
    let sign = (1..points.len()).map(|i| along(i - 1, i)).sum::<f64>().signum();
    let bad = |i: usize, j: usize| along(i, j) * sign < 0.0 || points[i].dist(points[j]) < 1e-5;
    let last = points.len() - 1;
    let mut out = vec![0];
    for i in 1..=last {
        while out.len() > 1 && bad(out[out.len() - 1], i) {
            out.pop();
        }
        if i == last || !bad(out[out.len() - 1], i) {
            out.push(i);
        }
    }
    out.into_iter().map(|i| points[i]).collect()
}

/// How far points are along a surface where only one of its parameters changes. None if both do.
fn along_a_line(s: &Nurbs, points: &[V3]) -> Option<Vec<f64>> {
    let mut feet = Vec::with_capacity(points.len());
    for p in points {
        let foot = s.foot(*p, None);
        let near = feet.last().copied().unwrap_or(v2(foot.u, foot.v));
        feet.push(v2(s.unwound(0, foot.u, near.x), s.unwound(1, foot.v, near.y)));
    }
    // At a tip the parameter across says nothing.
    let inner = if feet.len() > 3 { &feet[1..feet.len() - 1] } else { &feet[..] };
    let of = |q: &V2, dir: usize| if dir == 0 { q.x } else { q.y };
    let still = |dir: usize| {
        let (low, high) = s.range(dir);
        inner.iter().all(|q| (of(q, dir) - of(&inner[0], dir)).abs() < 1e-4 * (high - low))
    };
    let dir = (0..2).find(|dir| still(1 - dir))?;
    Some(feet.iter().map(|q| of(q, dir)).collect())
}

/// The length of an edge from one point of it past another to a third, in smaller steps where it bends.
fn stretch(p: V3, middle: Option<V3>, q: V3, on: &[&Surface; 2], depth: usize) -> f64 {
    let Some(middle) = middle else { return p.dist(q) };
    let (coarse, fine) = (p.dist(q), p.dist(middle) + middle.dist(q));
    if depth == 0 || fine - coarse < 1e-3 * coarse {
        return fine + (fine - coarse) / 3.0;
    }
    let half = |a: V3, b: V3| stretch(a, between(a, b, 0.5, on), b, on, depth - 1);
    half(p, middle) + half(middle, q)
}

/// A curve's length from evenly dense points: the chords' sum, corrected by comparing it with the
/// sum over every other point.
fn richer(points: &[V3]) -> f64 {
    let fine: f64 = points.windows(2).map(|w| w[0].dist(w[1])).sum();
    if points.len().is_multiple_of(2) {
        return fine;
    }
    let coarse: f64 = points.chunks(2).map(|c| c[0]).collect::<Vec<_>>().windows(2).map(|w| w[0].dist(w[1])).sum();
    fine + (fine - coarse) / 3.0
}

/// The faces round a vertex of the boundary, and the edges.
pub fn edges_at(brep: &Brep, vertex: u32) -> Vec<u32> {
    (0..brep.edges.len() as u32).filter(|&e| brep.edges[e as usize].vertices.contains(&vertex)).collect()
}
