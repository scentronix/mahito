//! The exact boundary of a solid: faces, edges and vertices with their true geometry, and what
//! they measure.

use std::f64::consts::TAU;
use std::sync::OnceLock;

use crate::boolean::ring;
use crate::math::{Frame, V2, V3, v2, v3};
use crate::nurbs::{Nurbs, NurbsCurve, SIDES};
use crate::solid::{Bounds, Facet, FxMap, Sets, Solid, edge_key, edges_of};
use crate::surface::{Surface, circles_shared, settle};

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

    /// Where a free-form edge between these surfaces turns back along x, y or z and can leave the box.
    fn turns(&self, on: &[&Surface; 2], within: &Bounds) -> Vec<V3> {
        let mut out = Vec::new();
        let way = |p: V3| on[0].normal(p).cross(on[1].normal(p));
        for w in self.points.windows(2) {
            let (p, q) = (w[0], w[1]);
            for axis in [V3::X, V3::Y, V3::Z] {
                // Between two points it goes no further out than they are apart.
                let room = |p: V3| (p - within.min).dot(axis).min((within.max - p).dot(axis));
                let (here, there) = (way(p).dot(axis), way(q).dot(axis));
                if here * there >= 0.0 || room(p).min(room(q)) > p.dist(q) {
                    continue;
                }
                // Half of what is left goes each time.
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..40 {
                    let half = (low + high) * 0.5;
                    match between(p, q, half, on) {
                        Some(r) if way(r).dot(axis) * here > 0.0 => low = half,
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
        let to_chord = |w: &[V3]| {
            let d = w[1] - w[0];
            let t = ((p - w[0]).dot(d) / d.dot(d).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
            p.dist(w[0].lerp(w[1], t))
        };
        self.points.windows(2).map(to_chord).fold(f64::INFINITY, f64::min)
    }

    pub fn kind(&self) -> &'static str {
        match self.curve {
            EdgeCurve::Line => "Line3D",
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
        Rule { t, d, w, g }
    })
}

/// Integrals over a patch of face: area, area × position, volume and volume × position.
#[derive(Clone, Copy, Default)]
struct Sums([f64; 8]);

impl Brep {
    pub fn of(solid: &Solid) -> Brep {
        let (mut brep, face_of, seams) = Brep::traced(solid);
        brep.measure(&face_of, &seams);
        brep.bounds = brep.exact_bounds();
        brep
    }

    /// The boundary without what it measures, which takes most of the time. With the face of every facet.
    pub(crate) fn traced(solid: &Solid) -> (Brep, Vec<u32>, Seams) {
        let solid = settled(solid);
        let seams = Seams::of(&solid);
        let (face_of, count) = connected_faces(&solid);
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
        brep.trace_seamed(&face_of, &seams, &parts);
        (brep, face_of, seams)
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

    fn measure(&mut self, face_of: &[u32], seams: &Seams) {
        let rule = rule();
        let solid = &self.solid;
        // Facet edges between two faces run along both surfaces; others along their own.
        let mut other: FxMap<(u32, u32), u32> = FxMap::default();
        for (i, facet) in solid.facets.iter().enumerate() {
            for (a, b) in edges_of(&facet.loops) {
                other.insert((b, a), i as u32);
            }
        }
        // Volumes are measured from a corner of the solid, so a far-off part loses no digits.
        let base = solid.points.first().copied().unwrap_or(V3::ZERO);
        let mut whole = Sums::default();
        // Where an edge of a free-form face runs, worked out once for both sides of it.
        let mut runs: FxMap<(u32, u32), [V3; NODES]> = FxMap::default();
        for (f, face) in self.faces.iter_mut().enumerate() {
            let record = &solid.faces[face.source as usize];
            let mut sums = Sums::default();
            let mut best = (-1.0, V3::ZERO);
            let mut feet: FxMap<u32, V2> = FxMap::default();
            for &i in &face.facets {
                let facet = &solid.facets[i as usize];
                let near = facet.loops[0].iter().fold(V3::ZERO, |s, &v| s + solid.points[v as usize])
                    * (1.0 / facet.loops[0].len() as f64);
                let chart = record.surface.chart(near);
                let mut part = Sums::default();
                let sheet = record
                    .surface
                    .free()
                    .map(|s| (s, sheet(s, facet, &solid.points, seams.centre[i as usize], &mut feet)));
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
                        let (low, high) = edge_key(a, b);
                        let run = runs.entry((low, high)).or_insert_with(|| {
                            let (p, q) = (solid.points[low as usize], solid.points[high as usize]);
                            let inner = |i: usize| (1..NODES - 1).contains(&i);
                            std::array::from_fn(|i| {
                                let at = p.lerp(q, rule.t[i]);
                                if inner(i) { settle(at, &on) } else { [p, q][usize::from(i > 0)] }
                            })
                        });
                        let mut run = *run;
                        if a > b {
                            run.reverse();
                        }
                        nodes = Some(run);
                    }
                    if let Some((s, sheet)) = &sheet {
                        let from = seams.centre[i as usize].x;
                        for path in sheet[k].paths(s, nodes.as_ref()) {
                            path_integral(rule, s, &path, from, base, &mut part);
                        }
                        continue;
                    }
                    edge_integral(
                        rule,
                        &chart,
                        &on[..surfaces],
                        nodes.as_ref(),
                        solid.points[a as usize],
                        solid.points[b as usize],
                        record,
                        base,
                        &mut part,
                    );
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
    fn trace_seamed(&mut self, face_of: &[u32], seams: &Seams, parts: &FxMap<(u32, u32), (u32, bool)>) {
        if seams.edges.is_empty() {
            return;
        }
        let mut after: FxMap<(u32, u32), u32> = FxMap::default();
        let mut starts: Vec<((u32, u32), u32)> = Vec::new();
        let mut seamed = vec![false; self.faces.len()];
        for (i, facet) in self.solid.facets.iter().enumerate() {
            for points in &facet.loops {
                let n = points.len();
                for k in 0..n {
                    let (a, b) = (points[k], points[(k + 1) % n]);
                    after.insert((a, b), points[(k + 2) % n]);
                    if parts.contains_key(&(a, b)) {
                        starts.push(((a, b), face_of[i]));
                    }
                    seamed[face_of[i] as usize] |= seams.edges.contains_key(&edge_key(a, b));
                }
            }
        }
        starts.sort_unstable();
        let mut done: FxMap<(u32, u32), ()> = FxMap::default();
        let mut found: Vec<Vec<Vec<(u32, bool)>>> = vec![Vec::new(); self.faces.len()];
        for (start, f) in starts.into_iter().filter(|(_, f)| seamed[*f as usize]) {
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

    /// The points where an edge goes furthest along these axes, if it is one of a free-form face.
    pub fn furthest(&self, e: usize, axes: &[V3]) -> Vec<V3> {
        let mut out = Vec::new();
        let on = self.edges[e].faces.map(|f| self.surface(f as usize));
        if self.edges[e].curve != EdgeCurve::Line && on.iter().any(|s| s.free().is_some()) {
            bulge(&self.edges[e], &on, axes, |p| out.push(p));
        }
        out
    }

    fn exact_bounds(&self) -> Bounds {
        let mut bounds = self.solid.bounds();
        // A curved face can bulge past every facet point: step onto the surface's own extremes.
        for (f, face) in self.faces.iter().enumerate() {
            let record = &self.solid.faces[face.source as usize];
            if record.surface.is_plane() {
                continue;
            }
            // Facets of a free-form face can lean over both ways at once.
            let least = if record.surface.free().is_some() { 0.97 } else { 0.99 };
            for axis in [V3::X, V3::Y, V3::Z] {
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
                        if let Some(p) = extreme(&record.surface, to, self.solid.points[facet.loops[0][0] as usize])
                            && match record.surface.free() {
                                Some(s) => {
                                    let foot = s.foot(p, None);
                                    self.over_free(s, f, &p, v2(foot.u, foot.v))
                                }
                                None => self.over_facet(facet, p),
                            }
                        {
                            bounds.min = bounds.min.min(p);
                            bounds.max = bounds.max.max(p);
                        }
                    }
                }
            }
        }
        let within = bounds;
        let mut take = |p: V3| (bounds.min, bounds.max) = (bounds.min.min(p), bounds.max.max(p));
        for edge in &self.edges {
            let on = edge.faces.map(|f| self.surface(f as usize));
            let free_form = edge.curve != EdgeCurve::Line && on.iter().any(|s| s.free().is_some());
            if free_form {
                bulge(edge, &on, &[V3::X, V3::Y, V3::Z], &mut take);
            }
            let (frame, long, short, start, sweep) = match &edge.curve {
                EdgeCurve::Line => continue,
                EdgeCurve::Circle { frame, r, start, sweep } => (frame, *r, *r, start, sweep),
                EdgeCurve::Ellipse { frame, major, minor, start, sweep } => (frame, *major, *minor, start, sweep),
                EdgeCurve::Free if free_form => continue,
                EdgeCurve::Free => {
                    edge.turns(&on, &within).into_iter().for_each(&mut take);
                    continue;
                }
            };
            for axis in [V3::X, V3::Y, V3::Z] {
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
            let centre = centre(s, facet, &self.solid.points);
            let sheet = sheet(s, facet, &self.solid.points, centre, &mut FxMap::default());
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

    /// An edge as a B-spline: exactly where it is a line, an arc or a curve of one of its surfaces
    /// where a parameter stands still, and else within 1e-7 cm.
    pub fn spline(&self, edge: usize) -> NurbsCurve {
        let edge = &self.edges[edge];
        let last = edge.points[edge.points.len() - 1];
        match &edge.curve {
            EdgeCurve::Line => return NurbsCurve::line(edge.points[0], last),
            EdgeCurve::Circle { frame, r, start, sweep } => return NurbsCurve::arc(frame, *r, *start, *sweep),
            _ => {}
        }
        let on = edge.faces.map(|f| self.surface(f as usize));
        on.iter().find_map(|s| still(s.free()?, &edge.points)).unwrap_or_else(|| fitted(&edge.points, &on))
    }
}

/// Where free-form faces that close on themselves do so, and for each facet of a free-form face
/// where it is on its surface.
pub(crate) struct Seams {
    centre: Vec<V2>,
    edges: FxMap<(u32, u32), ()>,
}

impl Seams {
    fn of(solid: &Solid) -> Seams {
        let mut out = Seams { centre: Vec::new(), edges: FxMap::default() };
        if !solid.faces.iter().any(|f| f.surface.free().is_some()) {
            return out;
        }
        let surface = |facet: &Facet| solid.faces[facet.face as usize].surface.free();
        out.centre =
            solid.facets.iter().map(|f| surface(f).map_or(v2(0.0, 0.0), |s| centre(s, f, &solid.points))).collect();
        let mut seen: FxMap<(u32, u32), u32> = FxMap::default();
        for (i, facet) in solid.facets.iter().enumerate() {
            let Some(s) = surface(facet).filter(|s| s.closed() != [false; 2]) else { continue };
            for (a, b) in edges_of(&facet.loops) {
                let Some(j) = seen.insert(edge_key(a, b), i as u32) else { continue };
                if solid.facets[j as usize].face != facet.face {
                    continue;
                }
                // The facets on its two sides are at the two ends of the parameter.
                let (p, q) = (out.centre[i], out.centre[j as usize]);
                if s.unwound(0, q.x, p.x) != q.x || s.unwound(1, q.y, p.y) != q.y {
                    out.edges.insert(edge_key(a, b), ());
                }
            }
        }
        out
    }
}

/// Where the middle of a facet is on its surface.
fn centre(s: &Nurbs, facet: &Facet, points: &[V3]) -> V2 {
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
fn sheet(s: &Nurbs, facet: &Facet, points: &[V3], centre: V2, feet: &mut FxMap<u32, V2>) -> Vec<SideRun> {
    let mut out: Vec<SideRun> = Vec::new();
    for ring in &facet.loops {
        let n = ring.len();
        let at: Vec<V2> = ring
            .iter()
            .map(|&v| {
                let foot = *feet.entry(v).or_insert_with(|| {
                    let foot = s.foot(points[v as usize], None);
                    v2(foot.u, foot.v)
                });
                v2(s.unwound(0, foot.x, centre.x), s.unwound(1, foot.y, centre.y))
            })
            .collect();
        // At a border that is a point the other parameter means nothing: it is that of the neighbour.
        let pole = |q: V2| {
            SIDES.into_iter().find(|side| {
                let (low, high) = s.range(side.0);
                s.is_pole(*side) && ([q.x, q.y][side.0] - s.end(*side)).abs() < 1e-6 * (high - low)
            })
        };
        let beside = |i: usize, j: usize| match pole(at[i]) {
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
    /// go along, and a border of the surface is straight; a cut goes through its `nodes`.
    fn paths(&self, s: &Nurbs, nodes: Option<&[V3; NODES]>) -> Vec<Path> {
        let mut out = Vec::with_capacity(2);
        if self.corner.dist(self.from) > 0.0 {
            out.push(Path::Straight(self.corner, self.from));
        }
        let straight = Path::Straight(self.from, self.to);
        let Some(nodes) = nodes else {
            out.push(straight);
            return out;
        };
        let near = |i: usize, from: V2| {
            let foot = s.foot(nodes[i], Some((from.x, from.y)));
            v2(s.unwound(0, foot.u, from.x), s.unwound(1, foot.v, from.y))
        };
        let middle = near(NODES / 2, (self.from + self.to) * 0.5);
        let on_border = SIDES.into_iter().any(|side| {
            let (low, high) = s.range(side.0);
            [self.from, middle, self.to].iter().all(|q| ([q.x, q.y][side.0] - s.end(side)).abs() < 1e-7 * (high - low))
        });
        if on_border {
            out.push(straight);
            return out;
        }
        let mut at = [self.from; NODES];
        for i in 1..NODES - 1 {
            at[i] = near(i, at[i - 1]);
        }
        at[NODES - 1] = self.to;
        out.push(Path::Through(at));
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
    for w in stops.windows(2).filter(|w| w[1] - w[0] > 1e-12) {
        for (x, weight) in rule.g {
            let (at, along) = path.at(rule, w[0] + (w[1] - w[0]) * x);
            let weight = weight * (w[1] - w[0]) * along.y;
            if weight == 0.0 {
                continue;
            }
            let (low, high) = (from.min(at.x), from.max(at.x));
            let mut ends = vec![low];
            ends.extend(s.spans(0)[1..].iter().map(|(knot, _)| *knot).filter(|knot| low < *knot && *knot < high));
            ends.push(high);
            for span in ends.windows(2) {
                let weight = weight * (span[1] - span[0]) * (at.x - from).signum();
                for (x, gw) in rule.g {
                    let spot = s.at(span[0] + (span[1] - span[0]) * x, at.y);
                    let (n, k) = (spot.du.cross(spot.dv), weight * gw);
                    let q = spot.p - base;
                    let area = n.len() * k;
                    let parts = [
                        area,
                        area * q.x,
                        area * q.y,
                        area * q.z,
                        q.dot(n) * k / 3.0,
                        0.5 * q.x * q.x * n.x * k,
                        0.5 * q.y * q.y * n.y * k,
                        0.5 * q.z * q.z * n.z * k,
                    ];
                    out.0.iter_mut().zip(parts).for_each(|(sum, part)| *sum += part);
                }
            }
        }
    }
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
                let at = |t: f64| settle(w[0].lerp(w[1], t), on);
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

/// The curve of a surface through points that all have one of its parameters in common.
fn still(s: &Nurbs, points: &[V3]) -> Option<NurbsCurve> {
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
        (last.u, last.v) = (s.unwound(0, foot.u, last.u), s.unwound(1, foot.v, last.v));
        feet[i] = v2(last.u, last.v);
    }
    (0..2).find_map(|dir| {
        let of = |q: &V2, dir: usize| [q.x, q.y][dir];
        let (low, high) = s.range(dir);
        let at = of(&feet[half], dir);
        let snapped = [low, high].into_iter().find(|end| (at - end).abs() < 1e-6 * (high - low)).unwrap_or(at);
        if feet.iter().any(|q| (of(q, dir) - at).abs() > 1e-6 * (high - low)) {
            return None;
        }
        let (low, high) = s.range(1 - dir);
        let end = |q: &V2| of(q, 1 - dir).clamp(low, high);
        let curve = s.iso(dir, snapped, end(&feet[0]), end(&feet[feet.len() - 1]));
        let near = |c: &NurbsCurve| {
            let (from, to) = c.range();
            c.at(from).dist(points[0]) < 1e-6 && c.at(to).dist(points[points.len() - 1]) < 1e-6
        };
        near(&curve).then_some(curve)
    })
}

/// A cubic through exact points in the exact directions, with more of them until it is as near in
/// between.
fn fitted(points: &[V3], on: &[&Surface; 2]) -> NurbsCurve {
    let way = |p: V3, rough: V3| {
        let along = on[0].normal(p).cross(on[1].normal(p));
        // Where the surfaces only touch, their normals say nothing.
        if along.len() < 1e-4 { rough.unit() } else { along.unit() * along.dot(rough).signum() }
    };
    let n = points.len();
    let mut nodes: Vec<(V3, V3)> =
        (0..n).map(|i| (points[i], way(points[i], points[(i + 1).min(n - 1)] - points[i.saturating_sub(1)]))).collect();
    // The length of the arc between two of them, from its chord and how far it turns.
    let long = |a: &(V3, V3), b: &(V3, V3)| {
        let chord = b.0 - a.0;
        let lean = (a.1 + b.1).dot(chord.unit()) * 0.5;
        chord.len() * (1.0 + (1.0 - lean.clamp(0.5, 1.0)) / 3.0)
    };
    for _ in 0..4 {
        let mut next = vec![nodes[0]];
        for w in nodes.windows(2) {
            let middle = (w[0].0 + w[1].0) * 0.5 + (w[0].1 - w[1].1) * (long(&w[0], &w[1]) / 8.0);
            let p = settle(middle, on);
            if p.dist(middle) > 5e-8 {
                next.push((p, way(p, w[1].0 - w[0].0)));
            }
            next.push(w[1]);
        }
        let same = next.len() == nodes.len();
        nodes = next;
        if same {
            break;
        }
    }
    let (mut knots, mut control, mut at) = (vec![0.0; 4], vec![nodes[0].0], 0.0);
    for w in nodes.windows(2) {
        let run = long(&w[0], &w[1]);
        at += run;
        control.extend([w[0].0 + w[0].1 * (run / 3.0), w[1].0 - w[1].1 * (run / 3.0), w[1].0]);
        knots.extend([at; 3]);
    }
    knots.push(at);
    NurbsCurve { degree: 3, knots, weights: vec![1.0; control.len()], points: control }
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

/// The point of a curve between two surfaces that is `t` of the way from `a` to `b`. None where they do not
/// quite meet: it would be anywhere.
fn between(a: V3, b: V3, t: f64, on: &[&Surface; 2]) -> Option<V3> {
    let (from, chord) = (a.lerp(b, t), a.dist(b));
    let p = settle(from, on);
    (p.dist(from) <= chord && on.iter().all(|s| s.dist(p).abs() < 1e-9)).then_some(p)
}

/// The point of a surface furthest along `to`, near `from` where there is a line of them.
fn extreme(surface: &Surface, to: V3, from: V3) -> Option<V3> {
    match *surface {
        Surface::Free(ref s) => {
            let near = s.foot(from, None);
            s.extreme(to, (near.u, near.v)).map(|spot| spot.p)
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

/// The solid with every point in its exact place. Where surfaces meet at a small angle, facets can
/// leave a sliver that the exact faces do not have. Its corners pass one another on the way to their
/// places and turn it inside out, so each edge that is turned round by that becomes one point.
fn settled(solid: &Solid) -> Solid {
    let mut out = solid.clone();
    let mut exact = settled_points(&out);
    let mut closed = false;
    for _ in 0..8 {
        let turned = turned(&out, &exact);
        if turned.is_empty() {
            break;
        }
        let mut off = strays(&out, &exact);
        let mut try_one = |edges: &[(u32, u32)]| {
            let Some(next) = closed_up(&out, edges) else { return false };
            let places = settled_points(&next);
            let strayed = strays(&next, &places);
            // Not all surfaces that would meet in the one point then have a point in common.
            // Or a body is all sliver, and nothing would be left of it.
            let left = Solid { points: places.clone(), ..next.clone() }.facet_volume();
            if strayed > off.max(1e-9) || left <= 0.0 || next.lumps().len() != out.lumps().len() {
                return false;
            }
            (out, exact, off, closed) = (next, places, strayed, true);
            true
        };
        if !try_one(&turned) && turned.iter().filter(|edge| try_one(&[**edge])).count() == 0 {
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

/// The edges that run the other way once their ends are in their places.
fn turned(solid: &Solid, exact: &[V3]) -> Vec<(u32, u32)> {
    let sides = solid.facets.iter().flat_map(|f| edges_of(&f.loops)).filter(|(a, b)| a < b);
    let along = |points: &[V3], a: u32, b: u32| points[b as usize] - points[a as usize];
    sides.filter(|&(a, b)| along(&solid.points, a, b).dot(along(exact, a, b)) < 0.0).collect()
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

/// How far a point is from the surfaces it should be on, at most.
fn strays(solid: &Solid, exact: &[V3]) -> f64 {
    let points = solid.facets.iter().flat_map(|f| f.loops.iter().flatten().map(move |&v| (f.face, v)));
    points.map(|(f, v)| solid.faces[f as usize].surface.dist(exact[v as usize]).abs()).fold(0.0, f64::max)
}

/// Every point, moved onto all the surfaces that meet there.
pub(crate) fn settled_points(solid: &Solid) -> Vec<V3> {
    // Facets are never further out than their chord height.
    settled_within(solid, 0.05 * solid.facets.len().min(20) as f64)
}

/// The same, with how far a point may move at most.
pub(crate) fn settled_within(solid: &Solid, far: f64) -> Vec<V3> {
    let mut at: Vec<Vec<u32>> = vec![Vec::new(); solid.points.len()];
    for facet in &solid.facets {
        for &v in facet.loops.iter().flatten() {
            let list = &mut at[v as usize];
            if !list.contains(&facet.face) {
                list.push(facet.face);
            }
        }
    }
    // On a seam a point is on both ends of its surface.
    let mut seamed: FxMap<u32, u32> = FxMap::default();
    let seams = Seams::of(solid).edges;
    for facet in solid.facets.iter().filter(|_| !seams.is_empty()) {
        for (a, b) in edges_of(&facet.loops).filter(|(a, b)| seams.contains_key(&edge_key(*a, *b))) {
            seamed.extend([(a, facet.face), (b, facet.face)]);
        }
    }
    let mut surfaces = Vec::new();
    let mut out = solid.points.clone();
    for (v, (p, faces)) in out.iter_mut().zip(&at).enumerate() {
        surfaces.clear();
        surfaces.extend(faces.iter().chain(seamed.get(&(v as u32))).map(|&f| &solid.faces[f as usize].surface));
        if surfaces.iter().any(|s| s.dist(*p).abs() > 1e-12) {
            let q = settle(*p, &surfaces);
            if q.dist(*p) < far {
                *p = q;
            }
        }
    }
    out
}

/// Numbers the connected parts of each face.
fn connected_faces(solid: &Solid) -> (Vec<u32>, usize) {
    let mut sets = Sets::new(solid.facets.len());
    let mut side: FxMap<(u32, u32), u32> = FxMap::default();
    for (i, facet) in solid.facets.iter().enumerate() {
        for (a, b) in edges_of(&facet.loops) {
            side.insert((a, b), i as u32);
        }
    }
    for (i, facet) in solid.facets.iter().enumerate() {
        for (a, b) in edges_of(&facet.loops) {
            if let Some(&j) = side.get(&(b, a))
                && solid.facets[j as usize].face == facet.face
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

/// The edges, the vertices, and if there are seams what the edges are made of.
fn trace_edges(solid: &Solid, face_of: &[u32], faces: &[BrepFace], seams: &Seams) -> (Vec<Edge>, Vec<V3>, Parts) {
    // Border segments, each directed with its face on the left and the other face noted.
    let mut left: FxMap<(u32, u32), u32> = FxMap::default();
    for (i, facet) in solid.facets.iter().enumerate() {
        for edge in edges_of(&facet.loops) {
            left.insert(edge, face_of[i]);
        }
    }
    let mut border: Vec<(u32, u32, [u32; 2])> = left
        .iter()
        .filter_map(|(&(a, b), &f)| {
            let g = *left.get(&(b, a))?;
            let rank = |f: u32| solid.faces[faces[f as usize].source as usize].rank;
            (f != g && (rank(g), f) < (rank(f), g)).then_some((a, b, [f, g]))
        })
        .collect();
    // A seam runs the way of the parameter along it.
    border.extend(seams.edges.keys().filter_map(|&(a, b)| {
        let f = *left.get(&(a, b))?;
        let s = solid.faces[faces[f as usize].source as usize].surface.free()?;
        let [p, q] = [a, b].map(|v| s.foot(solid.points[v as usize], None));
        let on = usize::from(s.closed()[0] && (!s.closed()[1] || (p.v - q.v).abs() > (p.u - q.u).abs()));
        let rises = [q.u - p.u, q.v - p.v][on] > 0.0;
        Some(if rises { (a, b, [f; 2]) } else { (b, a, [f; 2]) })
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
        list.len() != 2
            || border[list[0] as usize].2 != border[list[1] as usize].2
            || border[list[0] as usize].2.iter().all(halved)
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
        if !seams.edges.is_empty() {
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
    let n = points.len();
    let (first, last) = (points[0], points[n - 1]);
    let closed = vertices[0] == vertices[1];
    let done = |curve: EdgeCurve, length: f64, points: Vec<V3>| Edge { faces, curve, points, vertices, length };
    // All the way round: a short piece of many another curve is as close to a circle or an ellipse.
    // A free-form surface ends somewhere, so there the edge itself has to do, if it bends enough.
    let bounded = surfaces.iter().any(|s| s.free().is_some());
    let whole = |frame: &Frame, major: f64, minor: f64| {
        bounded && major < 1e3 * points.iter().map(|p| p.dist(first)).fold(0.0, f64::max)
            || (0..12).map(|i| (TAU * i as f64 / 12.0).sin_cos()).all(|(sin, cos)| {
                let s = frame.at(v2(major * cos, minor * sin));
                surfaces.iter().all(|surface| surface.has(s, 1e-7 * major.max(1.0)))
            })
    };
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
        let room = if touch { 1e-3 } else { 1e-6 } * r.max(1.0);
        if points.iter().all(|s| off(s, c, z, r) < room)
            && whole(&frame, r, r)
            && let Some((start, sweep)) = sweep(&points, &frame, 1.0)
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
        let mid = settle(points[0].lerp(points[1], 0.5), &surfaces);
        off_line(mid) < 1e-8
    } {
        return done(EdgeCurve::Line, first.dist(last), points);
    }
    // More points where there are few, all exact.
    let mut dense = Vec::with_capacity(n * 2);
    for w in points.windows(2) {
        dense.push(w[0]);
        dense.extend(between(w[0], w[1], 0.5, &surfaces));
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
        if dense.iter().all(|s| off(s, c, z, r) < 1e-6 * r.max(1.0))
            && whole(&frame, r, r)
            && let Some((start, sweep)) = sweep(&dense, &frame, 1.0)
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
            && whole(&frame, major, minor)
            && let Some((start, sweep)) = sweep(&dense, &frame, major / minor)
        {
            let (z, start) = if sweep < 0.0 { (-z, -start) } else { (z, start) };
            let frame = Frame::new(centre, z, frame.x);
            return done(EdgeCurve::Ellipse { frame, major, minor, start, sweep: sweep.abs() }, richer(&dense), points);
        }
    }
    let length = richer(&dense);
    done(EdgeCurve::Free, length, dense)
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
