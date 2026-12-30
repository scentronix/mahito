//! The exact boundary of a solid: faces, edges and vertices with their true geometry, and what
//! they measure.

use std::f64::consts::TAU;
use std::sync::OnceLock;

use crate::boolean::ring;
use crate::math::{Frame, V3, v2, v3};
use crate::solid::{Bounds, Facet, FxMap, Sets, Solid, edges_of};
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
        let (mut brep, face_of) = Brep::traced(solid);
        brep.measure(&face_of);
        brep.bounds = brep.exact_bounds();
        brep
    }

    /// The boundary without what it measures, which takes most of the time. With the face of every facet.
    pub(crate) fn traced(solid: &Solid) -> (Brep, Vec<u32>) {
        let solid = settled(solid);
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

        let (edges, vertices) = trace_edges(&solid, &face_of, &faces);
        let mut brep =
            Brep { faces, edges, vertices, volume: 0.0, area: 0.0, centre: V3::ZERO, bounds: Bounds::EMPTY, solid };
        brep.trace_loops();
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
        let mut other: FxMap<(u32, u32), u32> = FxMap::default();
        for (i, facet) in solid.facets.iter().enumerate() {
            for (a, b) in edges_of(&facet.loops) {
                other.insert((b, a), i as u32);
            }
        }
        // Volumes are measured from a corner of the solid, so a far-off part loses no digits.
        let base = solid.points.first().copied().unwrap_or(V3::ZERO);
        let mut whole = Sums::default();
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
                for (a, b) in edges_of(&facet.loops) {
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
                    edge_integral(
                        rule,
                        &chart,
                        &on[..surfaces],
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

    fn exact_bounds(&self) -> Bounds {
        let mut bounds = self.solid.bounds();
        // A curved face can bulge past every facet point: step onto the surface's own extremes.
        for face in &self.faces {
            let record = &self.solid.faces[face.source as usize];
            if record.surface.is_plane() {
                continue;
            }
            for axis in [V3::X, V3::Y, V3::Z] {
                for sign in [1.0, -1.0] {
                    let to = axis * sign;
                    for &i in &face.facets {
                        let facet = &self.solid.facets[i as usize];
                        // The extreme is where the normal is the axis direction; only a facet
                        // whose normal is close to it can hold it.
                        let n = if record.flip { -facet.flat.n } else { facet.flat.n };
                        if n.dot(to) < 0.99 {
                            continue;
                        }
                        if let Some(p) = extreme(&record.surface, to, self.solid.points[facet.loops[0][0] as usize])
                            && self.over_facet(facet, p)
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
            let (frame, long, short, start, sweep) = match &edge.curve {
                EdgeCurve::Line => continue,
                EdgeCurve::Circle { frame, r, start, sweep } => (frame, *r, *r, start, sweep),
                EdgeCurve::Ellipse { frame, major, minor, start, sweep } => (frame, *major, *minor, start, sweep),
                EdgeCurve::Free => {
                    let on = edge.faces.map(|f| self.surface(f as usize));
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
        let over = self.faces[f].facets.iter().any(|&i| {
            let facet = &self.solid.facets[i as usize];
            let slack = 0.02 * self.solid.facet_bounds(facet).size().max(1e-6);
            facet.flat.dist(q).abs() < slack && self.over_facet(facet, q)
        });
        over.then(|| surface.dist(p).abs())
    }
}

/// Adds `∮ G dv` along one facet edge, for each integrand.
#[allow(clippy::too_many_arguments)]
fn edge_integral(
    rule: &Rule,
    chart: &crate::surface::Chart,
    on: &[&Surface],
    a: V3,
    b: V3,
    face: &crate::solid::Face,
    base: V3,
    out: &mut Sums,
) {
    let mut uv = [(None, 0.0); NODES];
    for (i, slot) in uv.iter_mut().enumerate() {
        let p = a.lerp(b, rule.t[i]);
        let p = if i == 0 || i == NODES - 1 {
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
    let mut surfaces = Vec::new();
    let mut out = solid.points.clone();
    for (p, faces) in out.iter_mut().zip(&at) {
        surfaces.clear();
        surfaces.extend(faces.iter().map(|&f| &solid.faces[f as usize].surface));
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

fn trace_edges(solid: &Solid, face_of: &[u32], faces: &[BrepFace]) -> (Vec<Edge>, Vec<V3>) {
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
    let mut edges = Vec::new();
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
    (edges, vertices)
}

/// Finds out what curve an edge is from where it runs.
fn describe(points: Vec<V3>, faces: [u32; 2], vertices: [u32; 2], surfaces: [&Surface; 2]) -> Edge {
    let n = points.len();
    let (first, last) = (points[0], points[n - 1]);
    let closed = vertices[0] == vertices[1];
    let done = |curve: EdgeCurve, length: f64, points: Vec<V3>| Edge { faces, curve, points, vertices, length };
    // All the way round: a short piece of many another curve is as close to a circle or an ellipse.
    let whole = |frame: &Frame, major: f64, minor: f64| {
        (0..12).map(|i| (TAU * i as f64 / 12.0).sin_cos()).all(|(sin, cos)| {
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
