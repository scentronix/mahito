//! How far apart two solids are.
//!
//! The shortest way between two solids runs between two of their faces, edges and corners, and is
//! square to both. The facets tell where that can be: a facet is never further from its face than
//! its chord height, so pairs of facets that are further apart than the best answer so far are left
//! out. For the others the place is worked out on the exact surfaces and curves, and counts if it is
//! within the borders of the two.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::f64::consts::TAU;
use std::sync::Arc;

use crate::brep::{Brep, EdgeCurve};
use crate::math::{Frame, V3, WELD, v3};
use crate::solid::{Bounds, FxMap};
use crate::surface::{Surface, settle};

/// Which part of a solid is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    Whole,
    Face(usize),
    Edge(usize),
}

/// The shortest way between two shapes.
#[derive(Clone, Copy, Debug)]
pub struct Nearest {
    /// Zero where they touch, and where they overlap.
    pub distance: f64,
    pub points: [V3; 2],
}

/// A solid, or a face or edge of one, made ready to be asked how far it is from others.
pub struct Shape {
    pub(crate) brep: Arc<Brep>,
    extent: Extent,
    pub(crate) pieces: Vec<Piece>,
    pub(crate) nodes: Vec<Node>,
    /// The border of every face, in the pieces its edges are in.
    borders: Vec<Vec<Border>>,
    /// The triangles of every face, by their pieces.
    triangles: Vec<Vec<u32>>,
    /// Where an edge is half way along each of its chords.
    pub(crate) middles: FxMap<[u64; 6], V3>,
}

/// What a piece is a piece of.
#[derive(Clone, Copy, Debug)]
pub(crate) enum On {
    Corner,
    Edge(u32),
    Face(u32),
}

/// A corner, a chord of an edge or a triangle of a face.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Piece {
    pub points: [V3; 3],
    pub count: usize,
    pub on: On,
    /// How far what it stands for can be from it.
    pub slack: f64,
    pub bounds: Bounds,
}

/// A stretch of a face's border, walked with the face on the left.
struct Border {
    a: V3,
    b: V3,
    edge: u32,
}

/// Part of the tree over the pieces: two nodes below it, or a range of pieces.
pub(crate) struct Node {
    pub bounds: Bounds,
    pub below: Option<[u32; 2]>,
    pub range: (u32, u32),
}

/// Where a point may go: nowhere, along a curve or over a surface.
pub(crate) enum Track<'a> {
    Corner,
    Curve(&'a EdgeCurve, [V3; 2], [&'a Surface; 2]),
    Surface(&'a Surface),
}

/// A direction something may move in, and how its way bends.
pub(crate) type Way = (V3, V3);

/// The unit normal and the two directions of curvature with how much a surface curves in them.
fn curvature(surface: &Surface, p: V3) -> (V3, [(V3, f64); 2]) {
    if let Some(s) = surface.free() {
        let foot = s.foot(p, None);
        return s.curvature(foot.u, foot.v);
    }
    let n = surface.normal(p);
    let (o, axis, along) = match *surface {
        Surface::Plane { .. } => {
            let x = n.any_perpendicular();
            return (n, [(x, 0.0), (n.cross(x), 0.0)]);
        }
        Surface::Sphere { r, .. } => {
            let x = n.any_perpendicular();
            return (n, [(x, 1.0 / r), (n.cross(x), 1.0 / r)]);
        }
        Surface::EllipticalCylinder { axis, major, minor, .. } => {
            // How far the ellipse goes along the normal, by its half axes.
            let (long, round) = (major.len(), axis.cross(n));
            let reach = n.dot(major).hypot(n.dot(axis.cross(major)) * minor / long);
            return (n, [(round, reach.powi(3) / (long * minor).powi(2)), (n.cross(round), 0.0)]);
        }
        Surface::Cylinder { o, axis, .. } | Surface::Cone { o, axis, .. } => (o, axis, 0.0),
        Surface::Torus { o, axis, minor, .. } => (o, axis, 1.0 / minor),
        Surface::Free(_) => unreachable!("it knows its own curvature"),
    };
    let d = p - o;
    let out = d - axis * d.dot(axis);
    let round = axis.cross(out).unit();
    (n, [(round, n.dot(out.unit()) / out.len().max(1e-12)), (n.cross(round), along)])
}

/// The half axes of an arc, round or elliptical, and the angle at which it comes nearest to `p`.
fn turn(curve: &EdgeCurve, p: V3) -> (&Frame, [f64; 2], f64) {
    let (frame, half) = match curve {
        EdgeCurve::Circle { frame, r, .. } => (frame, [*r, *r]),
        EdgeCurve::Ellipse { frame, major, minor, .. } => (frame, [*major, *minor]),
        EdgeCurve::Line | EdgeCurve::Free => unreachable!("it does not turn about anything"),
    };
    let q = frame.flat(p);
    (frame, half, (q.y / half[1]).atan2(q.x / half[0]))
}

impl Track<'_> {
    /// The place near `p` that is on it.
    fn onto(&self, p: V3) -> V3 {
        match self {
            Track::Corner => p,
            Track::Surface(surface) => surface.project(p),
            Track::Curve(curve, ends, surfaces) => match curve {
                EdgeCurve::Line => {
                    let d = (ends[1] - ends[0]).unit();
                    ends[0] + d * d.dot(p - ends[0])
                }
                EdgeCurve::Free => settle(p, surfaces),
                round => {
                    let (frame, [major, minor], angle) = turn(round, p);
                    frame.point(v3(major * angle.cos(), minor * angle.sin(), 0.0))
                }
            },
        }
    }

    /// The ways to go from a point on it.
    pub fn ways(&self, p: V3) -> Vec<Way> {
        match self {
            Track::Corner => Vec::new(),
            Track::Surface(surface) => {
                let (n, round) = curvature(surface, p);
                round.iter().map(|(d, k)| (*d, n * -k)).collect()
            }
            Track::Curve(curve, ends, surfaces) => vec![match curve {
                EdgeCurve::Line => ((ends[1] - ends[0]).unit(), V3::ZERO),
                EdgeCurve::Free => {
                    let [(n, round), (m, other)] = surfaces.map(|s| curvature(s, p));
                    let t = n.cross(m).unit();
                    let bend = |ways: [(V3, f64); 2]| -ways.iter().map(|(d, k)| k * d.dot(t) * d.dot(t)).sum::<f64>();
                    let (h, g, c) = (bend(round), bend(other), n.dot(m));
                    let det = (1.0 - c * c).max(1e-9);
                    (t, n * ((h - c * g) / det) + m * ((g - c * h) / det))
                }
                round => {
                    let (frame, [major, minor], angle) = turn(round, p);
                    let (s, c) = angle.sin_cos();
                    let first = frame.dir(v3(-major * s, minor * c, 0.0));
                    let second = frame.dir(v3(-major * c, -minor * s, 0.0));
                    let t = first.unit();
                    (t, (second - t * t.dot(second)) * (1.0 / first.dot(first)))
                }
            }],
        }
    }
}

/// Solves `h · x = g` for a matrix that is positive definite, or tells that it is not.
fn solve(h: &[[f64; 4]; 4], g: &[f64; 4], n: usize) -> Option<[f64; 4]> {
    let mut l = [[0.0; 4]; 4];
    for i in 0..n {
        for j in 0..=i {
            let sum: f64 = (0..j).map(|k| l[i][k] * l[j][k]).sum();
            let rest = h[i][j] - sum;
            l[i][j] = if i == j { if rest > 0.0 { rest.sqrt() } else { return None } } else { rest / l[j][j] };
        }
    }
    let mut x = *g;
    for i in 0..n {
        x[i] = (x[i] - (0..i).map(|k| l[i][k] * x[k]).sum::<f64>()) / l[i][i];
    }
    for i in (0..n).rev() {
        x[i] = (x[i] - (i + 1..n).map(|k| l[k][i] * x[k]).sum::<f64>()) / l[i][i];
    }
    Some(x)
}

/// Moves two points over their tracks until they are nowhere closer nearby: Newton's method, held
/// to steps that bring them closer and are no longer than `reach`.
fn approach(a: &Track, b: &Track, p: V3, q: V3, reach: f64) -> (V3, V3) {
    let (mut p, mut q) = (a.onto(p), b.onto(q));
    let mut far = p.dist(q);
    let mut hold = 1e-12;
    let mut still = 0;
    for _ in 0..200 {
        let (on_a, on_b) = (a.ways(p), b.ways(q));
        let (m, n) = (on_a.len(), on_a.len() + on_b.len());
        if n == 0 || far < 1e-13 {
            break;
        }
        let r = p - q;
        let (mut h, mut g) = ([[0.0; 4]; 4], [0.0; 4]);
        for (i, (d, bend)) in on_a.iter().enumerate() {
            (h[i][i], g[i]) = (1.0 + r.dot(*bend), -r.dot(*d));
        }
        for (j, (d, bend)) in on_b.iter().enumerate() {
            (h[m + j][m + j], g[m + j]) = (1.0 - r.dot(*bend), r.dot(*d));
            for (i, (e, _)) in on_a.iter().enumerate() {
                h[i][m + j] = -e.dot(*d);
                h[m + j][i] = h[i][m + j];
            }
        }
        let mut gained = None;
        while hold < 1e8 {
            let mut held = h;
            (0..n).for_each(|i| held[i][i] += hold);
            if let Some(x) = solve(&held, &g, n) {
                let along = |ways: &[Way], x: &[f64]| {
                    let step = ways.iter().zip(x).fold(V3::ZERO, |sum, ((d, _), x)| sum + *d * *x);
                    step * (reach / step.len().max(reach))
                };
                let (p1, q1) = (a.onto(p + along(&on_a, &x[..m])), b.onto(q + along(&on_b, &x[m..])));
                if p1.dist(q1) <= far {
                    gained = Some(far - p1.dist(q1));
                    (p, q, far) = (p1, q1, p1.dist(q1));
                    hold = (hold * 0.1).max(1e-12);
                    break;
                }
            }
            hold *= 10.0;
        }
        still = if gained.is_some_and(|g| g > 1e-15 * far.max(1.0)) { 0 } else { still + 1 };
        if gained.is_none() || still > 1 {
            break;
        }
    }
    (p, q)
}

/// The nearest points of two segments.
fn between_segments(a: [V3; 2], b: [V3; 2]) -> [V3; 2] {
    let (d, e, r) = (a[1] - a[0], b[1] - b[0], a[0] - b[0]);
    let (dd, ee, de) = (d.dot(d), e.dot(e), d.dot(e));
    let (dr, er) = (d.dot(r), e.dot(r));
    let det = dd * ee - de * de;
    let mut s = if det > 1e-14 * dd * ee {
        ((de * er - dr * ee) / det).clamp(0.0, 1.0)
    } else if dd > 0.0 {
        // Side by side: the middle of what they have beside each other.
        let ends = [-dr / dd, (de - dr) / dd].map(|s| s.clamp(0.0, 1.0));
        (ends[0] + ends[1]) * 0.5
    } else {
        0.0
    };
    let mut t = if ee > 0.0 { (de * s + er) / ee } else { 0.0 };
    if !(0.0..=1.0).contains(&t) {
        t = t.clamp(0.0, 1.0);
        s = if dd > 0.0 { ((de * t - dr) / dd).clamp(0.0, 1.0) } else { 0.0 };
    }
    [a[0] + d * s, b[0] + e * t]
}

/// The nearest points of two pieces. Where many are equally near it is a place in the middle of them,
/// which is less often on a border.
pub(crate) fn between(a: &Piece, b: &Piece) -> [V3; 2] {
    let mut best = (f64::INFINITY, [V3::ZERO; 2], 0.0);
    let mut offer = |p: V3, q: V3| {
        let d = p.dist(q);
        if d < best.0 - 1e-12 {
            best = (d, [p, q], 1.0);
        } else if d < best.0 + 1e-12 {
            best = (best.0, [best.1[0] + p, best.1[1] + q], best.2 + 1.0);
        }
    };
    for s in a.sides() {
        for t in b.sides() {
            let [p, q] = between_segments(s, t);
            offer(p, q);
        }
    }
    for (piece, other, turned) in [(a, b, false), (b, a, true)] {
        let [p, q, r] = piece.points;
        let n = (q - p).cross(r - p);
        if piece.count < 3 || n.len() < 1e-14 {
            continue;
        }
        let n = n.unit();
        let over = |x: V3| [(p, q), (q, r), (r, p)].iter().all(|(s, t)| (*t - *s).cross(x - *s).dot(n) >= 0.0);
        for [s, t] in other.sides() {
            let (hs, ht) = ((s - p).dot(n), (t - p).dot(n));
            // Its start, which is the end of another, and where it goes through.
            let through = (hs * ht < 0.0).then(|| s.lerp(t, hs / (hs - ht)));
            for (x, foot) in [Some((s, s - n * hs)), through.map(|x| (x, x))].into_iter().flatten() {
                if over(foot) {
                    if turned { offer(x, foot) } else { offer(foot, x) }
                }
            }
        }
    }
    best.1.map(|sum| sum * (1.0 / best.2))
}

/// How far apart two boxes are.
pub(crate) fn apart(a: &Bounds, b: &Bounds) -> f64 {
    let gap = |low: f64, high: f64, other_low: f64, other_high: f64| (other_low - high).max(low - other_high).max(0.0);
    v3(
        gap(a.min.x, a.max.x, b.min.x, b.max.x),
        gap(a.min.y, a.max.y, b.min.y, b.max.y),
        gap(a.min.z, a.max.z, b.min.z, b.max.z),
    )
    .len()
}

/// How far apart two surfaces are that are equally far apart everywhere: no part of one is nearer to
/// the other, so there is no need to look further than the first that is found.
fn even_gap(a: &Surface, b: &Surface) -> f64 {
    let same_line = |o: V3, d: V3, p: V3, e: V3| d.cross(e).len() < 1e-12 && (p - o).cross(d).len() < 1e-12;
    match (a, b) {
        (Surface::Plane { o, n }, Surface::Plane { o: p, n: m }) if n.cross(*m).len() < 1e-12 => {
            (*p - *o).dot(*n).abs()
        }
        (Surface::Cylinder { o, axis, r }, Surface::Cylinder { o: p, axis: e, r: s })
            if same_line(*o, *axis, *p, *e) =>
        {
            (r - s).abs()
        }
        (Surface::Sphere { o, r }, Surface::Sphere { o: p, r: s }) if o.dist(*p) < 1e-12 => (r - s).abs(),
        (Surface::Torus { o, axis, major, minor }, Surface::Torus { o: p, axis: e, major: m, minor: s })
            if o.dist(*p) < 1e-12 && axis.cross(*e).len() < 1e-12 && (major - m).abs() < 1e-12 =>
        {
            (minor - s).abs()
        }
        _ => 0.0,
    }
}

pub(crate) fn curve(brep: &Brep, e: u32) -> Track<'_> {
    let edge = &brep.edges[e as usize];
    let ends = [edge.points[0], edge.points[edge.points.len() - 1]];
    Track::Curve(&edge.curve, ends, edge.faces.map(|f| brep.surface(f as usize)))
}

/// Two nodes or two pieces to look at, the nearest first.
struct Task {
    least: f64,
    a: u32,
    b: u32,
    /// The nearest points of two pieces, once they are known.
    from: Option<[V3; 2]>,
}

impl PartialEq for Task {
    fn eq(&self, other: &Task) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Task {}

impl PartialOrd for Task {
    fn partial_cmp(&self, other: &Task) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Task {
    fn cmp(&self, other: &Task) -> Ordering {
        // Of equals the deeper ones, which are numbered later: they soon tell how near it can be.
        let key = |t: &Task| (t.from.is_some(), t.a + t.b, t.a);
        other.least.total_cmp(&self.least).then_with(|| key(self).cmp(&key(other)))
    }
}

/// The same for a point and its neighbour, whichever comes first.
pub(crate) fn chord_key(a: V3, b: V3) -> [u64; 6] {
    let bits = |p: V3| p.array().map(|v| (v + 0.0).to_bits());
    let (a, b) = (bits(a), bits(b));
    let (a, b) = if a < b { (a, b) } else { (b, a) };
    [a[0], a[1], a[2], b[0], b[1], b[2]]
}

impl Shape {
    pub fn new(brep: Arc<Brep>, extent: Extent) -> Shape {
        let mut shape = Shape {
            extent,
            pieces: Vec::new(),
            nodes: Vec::new(),
            borders: (0..brep.faces.len()).map(|_| Vec::new()).collect(),
            triangles: vec![Vec::new(); brep.faces.len()],
            middles: FxMap::default(),
            brep: brep.clone(),
        };
        let wanted = |on: On| match (extent, on) {
            (Extent::Whole, _) => true,
            (Extent::Face(f), On::Face(g)) => f == g as usize,
            (Extent::Face(f), On::Edge(e)) => brep.edges[e as usize].faces.contains(&(f as u32)),
            (Extent::Edge(e), On::Edge(d)) => e == d as usize,
            _ => false,
        };

        let mut corners: Vec<u32> = Vec::new();
        for (e, edge) in brep.edges.iter().enumerate() {
            let track = curve(&brep, e as u32);
            for w in edge.points.windows(2) {
                let middle = w[0].lerp(w[1], 0.5);
                let on = if edge.curve == EdgeCurve::Line { middle } else { track.onto(middle) };
                shape.middles.insert(chord_key(w[0], w[1]), on);
                if wanted(On::Edge(e as u32)) {
                    let slack = 1.2 * on.dist(middle);
                    shape.pieces.push(Piece::new([w[0], w[1], w[1]], 2, On::Edge(e as u32), slack));
                }
            }
            if edge.curve == EdgeCurve::Free {
                // Its points are twice as dense as the facets'.
                for w in edge.points.windows(3).step_by(2) {
                    shape.middles.insert(chord_key(w[0], w[2]), w[1]);
                }
            }
            if wanted(On::Edge(e as u32)) {
                corners.extend(edge.vertices);
            }
        }

        corners.sort_unstable();
        corners.dedup();
        let corners = corners.iter().map(|v| Piece::new([brep.vertices[*v as usize]; 3], 1, On::Corner, 0.0));
        shape.pieces.extend(corners);

        let mut face_of = vec![0; brep.solid.facets.len()];
        for (f, face) in brep.faces.iter().enumerate() {
            face.facets.iter().for_each(|&i| face_of[i as usize] = f as u32);
        }
        for (t, facet) in brep.solid.triangles() {
            let f = face_of[facet as usize];
            if !wanted(On::Face(f)) {
                continue;
            }
            let [p, q, r] = t.map(|v| brep.solid.points[v as usize]);
            let surface = brep.surface(f as usize);
            let middles = [p.lerp(q, 0.5), q.lerp(r, 0.5), r.lerp(p, 0.5), (p + q + r) * (1.0 / 3.0)];
            let bulge = middles.iter().map(|m| surface.dist(*m).abs()).fold(0.0, f64::max);
            let height = |(a, b): &(V3, V3)| {
                shape.middles.get(&chord_key(*a, *b)).map_or(0.0, |m| 1.2 * m.dist(a.lerp(*b, 0.5)))
            };
            let rim = [(p, q), (q, r), (r, p)].iter().map(height).fold(0.0, f64::max);
            shape.triangles[f as usize].push(shape.pieces.len() as u32);
            shape.pieces.push(Piece::new([p, q, r], 3, On::Face(f), 1.5 * bulge + rim));
            // A tip is part of its face and no edge has it, but the surface has no normal there.
            if let Surface::Cone { o, axis, .. } | Surface::Torus { o, axis, .. } = *surface {
                let on_axis = |p: &V3| (*p - o).cross(axis).len() < 1e-9;
                let tips = [p, q, r].into_iter().filter(on_axis);
                shape.pieces.extend(tips.map(|p| Piece::new([p; 3], 1, On::Corner, 0.0)));
            }
        }
        for (f, face) in brep.faces.iter().enumerate() {
            for &(edge, forward) in face.loops.iter().flatten() {
                for w in brep.edges[edge as usize].points.windows(2) {
                    let (a, b) = if forward { (w[0], w[1]) } else { (w[1], w[0]) };
                    shape.borders[f].push(Border { a, b, edge });
                }
            }
        }
        shape.grow();
        shape
    }

    /// Builds the tree over the pieces, which puts them in its order.
    fn grow(&mut self) {
        let mut order: Vec<u32> = (0..self.pieces.len() as u32).collect();
        let join = |ids: &[u32]| ids.iter().fold(Bounds::EMPTY, |b, &i| b.join(&self.pieces[i as usize].bounds));
        let mut nodes = vec![Node { bounds: join(&order), below: None, range: (0, order.len() as u32) }];
        let mut i = 0;
        while i < nodes.len() {
            let (from, to) = nodes[i].range;
            if to - from > 4 {
                let size = nodes[i].bounds.max - nodes[i].bounds.min;
                let part = &mut order[from as usize..to as usize];
                let key = |id: &u32| {
                    let c = self.pieces[*id as usize].bounds.centre();
                    if size.x >= size.y && size.x >= size.z {
                        c.x
                    } else if size.y >= size.z {
                        c.y
                    } else {
                        c.z
                    }
                };
                let half = part.len() / 2;
                part.select_nth_unstable_by(half, |a, b| key(a).total_cmp(&key(b)).then(a.cmp(b)));
                let middle = from + half as u32;
                let first = nodes.len() as u32;
                for range in [(from, middle), (middle, to)] {
                    let bounds = join(&order[range.0 as usize..range.1 as usize]);
                    nodes.push(Node { bounds, below: None, range });
                }
                nodes[i].below = Some([first, first + 1]);
            }
            i += 1;
        }
        let mut place = vec![0; order.len()];
        order.iter().enumerate().for_each(|(at, &id)| place[id as usize] = at as u32);
        self.triangles.iter_mut().flatten().for_each(|t| *t = place[*t as usize]);
        self.pieces = order.iter().map(|&i| self.pieces[i as usize]).collect();
        self.nodes = nodes;
    }

    /// How far a box is at least from the pieces of a node without others below it. A long or large
    /// piece that lies askew is far from most of its own box.
    pub(crate) fn off(&self, node: &Node, other: &Bounds) -> f64 {
        if node.below.is_some() {
            return 0.0;
        }
        let (centre, half) = (other.centre(), other.size() * 0.5);
        let pieces = &self.pieces[node.range.0 as usize..node.range.1 as usize];
        pieces.iter().map(|p| p.off(centre) - p.slack).fold(f64::INFINITY, f64::min) - half
    }

    fn track(&self, on: On) -> Track<'_> {
        match on {
            On::Corner => Track::Corner,
            On::Edge(e) => curve(&self.brep, e),
            On::Face(f) => Track::Surface(self.brep.surface(f as usize)),
        }
    }

    /// The faces a piece is on, as far as that is known.
    pub(crate) fn faces(&self, on: On) -> Vec<u32> {
        match on {
            On::Corner => Vec::new(),
            On::Edge(e) => self.brep.edges[e as usize].faces.to_vec(),
            On::Face(f) => vec![f],
        }
    }

    /// Whether a point of the curve or surface something is on is within its ends or borders.
    fn within(&self, on: On, p: V3) -> bool {
        match on {
            On::Corner => true,
            On::Edge(e) => {
                let edge = &self.brep.edges[e as usize];
                match &edge.curve {
                    round @ (EdgeCurve::Circle { start, sweep, .. } | EdgeCurve::Ellipse { start, sweep, .. }) => {
                        let (_, [_, minor], angle) = turn(round, p);
                        let past = (angle - start).rem_euclid(TAU);
                        past <= sweep + SLIP / minor || past >= TAU - SLIP / minor
                    }
                    EdgeCurve::Line | EdgeCurve::Free => edge.points.windows(2).any(|w| {
                        let d = w[1] - w[0];
                        let (t, slip) = ((p - w[0]).dot(d) / d.dot(d), SLIP / d.len());
                        (-slip..=1.0 + slip).contains(&t) && p.dist(w[0].lerp(w[1], t)) <= 0.2 * d.len()
                    }),
                }
            }
            On::Face(f) => self.over(f as usize, p),
        }
    }

    /// Whether a point of a face's surface is on the face. The facets decide, but for the slivers
    /// between their outer sides and the exact edges.
    fn over(&self, f: usize, p: V3) -> bool {
        let surface = self.brep.surface(f);
        if surface.dist(p).abs() > SLIP {
            return false;
        }
        let around = |a: V3, b: V3, room: f64| {
            let (low, high) = (a.min(b), a.max(b));
            let inside = |v: f64, low: f64, high: f64| v >= low - room && v <= high + room;
            inside(p.x, low.x, high.x) && inside(p.y, low.y, high.y) && inside(p.z, low.z, high.z)
        };
        for border in &self.borders[f] {
            if self.brep.edges[border.edge as usize].curve == EdgeCurve::Line {
                continue;
            }
            let (a, d) = (border.a, border.b - border.a);
            if !around(a, border.b, 0.2 * d.len()) {
                continue;
            }
            let t = (p - a).dot(d) / d.dot(d);
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            // The place of the edge straight across the chord from there.
            let track = curve(&self.brep, border.edge);
            let mut on = a + d * t;
            let mut edge = track.onto(on);
            for _ in 0..4 {
                on += d * (t - (edge - a).dot(d) / d.dot(d));
                edge = track.onto(on);
            }
            let inward = self.brep.normal(f, a + d * 0.5).cross(d).unit();
            let (height, of_edge) = ((p - a).dot(inward), (edge - a).dot(inward));
            if of_edge < 0.0 && height >= of_edge - SLIP && height <= 0.0 {
                return true;
            }
            if of_edge >= 0.0 && height >= -SLIP && height < of_edge - SLIP {
                return false;
            }
        }
        self.triangles[f].iter().any(|&i| {
            let piece = &self.pieces[i as usize];
            let [a, b, c] = piece.points;
            let box_of = &piece.bounds;
            // Two triangles share the plane between them, which stands on the surface.
            around(box_of.min, box_of.max, SLIP)
                && [(a, b), (b, c), (c, a)].iter().all(|(s, t)| {
                    let inward = self.brep.normal(f, s.lerp(*t, 0.5)).cross(*t - *s);
                    (p - *s).dot(inward) >= -SLIP * inward.len()
                })
        })
    }

    /// Which way is out of the solid at the place `p` of its boundary, for a point that has no nearer
    /// place on it. It decides by the surfaces: the facets are not quite where those are.
    fn outward(&self, on: On, p: V3) -> V3 {
        let sum = |all: V3, n: V3| all + n;
        match on {
            On::Edge(_) | On::Face(_) => {
                self.faces(on).iter().map(|&f| self.brep.normal(f as usize, p)).fold(V3::ZERO, sum)
            }
            // The faces round a corner count for the angle they have there.
            On::Corner => {
                let there = self.pieces.iter().filter_map(|piece| {
                    let On::Face(f) = piece.on else { return None };
                    let at = piece.points.iter().position(|q| q.dist(p) < WELD)?;
                    let [q, r] = [1, 2].map(|i| (piece.points[(at + i) % 3] - p).unit());
                    Some(self.brep.normal(f as usize, p + (q + r) * WELD) * q.dot(r).clamp(-1.0, 1.0).acos())
                });
                there.fold(V3::ZERO, sum)
            }
        }
    }
}

/// How far a place may be past a border or off a surface and still count as on it: more than rounding
/// makes it, and less than anybody can tell.
pub(crate) const SLIP: f64 = 1e-9;

impl Piece {
    fn new(points: [V3; 3], count: usize, on: On, slack: f64) -> Piece {
        let b = Bounds::of(points.into_iter());
        let room = v3(slack, slack, slack);
        Piece { points, count, on, slack, bounds: Bounds { min: b.min - room, max: b.max + room } }
    }

    /// The segments round it. Those of a corner and a chord are there both ways, or have no length.
    fn sides(&self) -> impl Iterator<Item = [V3; 2]> + '_ {
        (0..self.count).map(|i| [self.points[i], self.points[(i + 1) % self.count]])
    }

    fn off(&self, p: V3) -> f64 {
        let [a, b, c] = self.points;
        let n = (b - a).cross(c - a);
        if n.len() > 1e-14 && [(a, b), (b, c), (c, a)].iter().all(|(s, t)| (*t - *s).cross(p - *s).dot(n) >= 0.0) {
            return (p - a).dot(n.unit()).abs();
        }
        let side = |s: V3, t: V3| {
            let along = ((p - s).dot(t - s) / (t - s).dot(t - s).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
            p.dist(s.lerp(t, along))
        };
        side(a, b).min(side(b, c)).min(side(c, a))
    }

    fn middle(&self) -> V3 {
        self.points.iter().fold(V3::ZERO, |sum, p| sum + *p) * (1.0 / 3.0)
    }

    fn size(&self) -> f64 {
        let [p, q, r] = self.points;
        p.dist(q).max(q.dist(r)).max(r.dist(p))
    }
}

/// Goes through the places where two shapes can be nearest, those that promise most first, until none
/// can be nearer than `best`. `visit` is shown each and answers how near is near enough from then on.
/// Only what `counts` is looked at.
pub(crate) fn search(
    a: &Shape,
    b: &Shape,
    mut best: f64,
    counts: impl Fn(On, On) -> bool,
    mut visit: impl FnMut(On, On, V3, V3) -> f64,
) {
    let mut tasks = BinaryHeap::new();
    let nodes = |i: u32, j: u32| {
        let (one, two) = (&a.nodes[i as usize], &b.nodes[j as usize]);
        let least = apart(&one.bounds, &two.bounds).max(a.off(one, &two.bounds)).max(b.off(two, &one.bounds));
        Task { least, a: i, b: j, from: None }
    };
    if a.pieces.is_empty() || b.pieces.is_empty() {
        return;
    }
    tasks.push(nodes(0, 0));
    let mut gaps: FxMap<(u32, u32), f64> = FxMap::default();
    while let Some(task) = tasks.pop() {
        if task.least >= best {
            return;
        }
        if let Some([p, q]) = task.from {
            let (one, two) = (&a.pieces[task.a as usize], &b.pieces[task.b as usize]);
            let reach = one.size().max(two.size()).max(WELD);
            // Not from the very tip of a cone, where its surface goes no particular way.
            let (p, q) = (p.lerp(one.middle(), 0.01), q.lerp(two.middle(), 0.01));
            let (p, q) = approach(&a.track(one.on), &b.track(two.on), p, q, reach);
            if p.dist(q) < best && a.within(one.on, p) && b.within(two.on, q) {
                best = visit(one.on, two.on, p, q);
            }
            continue;
        }
        let (one, two) = (&a.nodes[task.a as usize], &b.nodes[task.b as usize]);
        match (one.below, two.below) {
            (None, None) => {
                for i in one.range.0..one.range.1 {
                    for j in two.range.0..two.range.1 {
                        let (p, q) = (&a.pieces[i as usize], &b.pieces[j as usize]);
                        if apart(&p.bounds, &q.bounds) >= best || !counts(p.on, q.on) {
                            continue;
                        }
                        let from = between(p, q);
                        let mut least = from[0].dist(from[1]) - p.slack - q.slack;
                        for f in a.faces(p.on) {
                            for g in b.faces(q.on) {
                                let gap = gaps.entry((f, g)).or_insert_with(|| {
                                    even_gap(a.brep.surface(f as usize), b.brep.surface(g as usize))
                                });
                                least = least.max(*gap);
                            }
                        }
                        if least < best {
                            tasks.push(Task { least, a: i, b: j, from: Some(from) });
                        }
                    }
                }
            }
            (Some(below), other) if other.is_none() || one.bounds.size() >= two.bounds.size() => {
                tasks.extend(below.map(|i| nodes(i, task.b)).into_iter().filter(|t| t.least < best));
            }
            (_, Some(below)) => tasks.extend(below.map(|j| nodes(task.a, j)).into_iter().filter(|t| t.least < best)),
            (Some(_), None) => {}
        }
    }
}

/// The shortest way between two shapes, unless they are `within` or further apart.
pub fn nearest(a: &Shape, b: &Shape, within: f64) -> Option<Nearest> {
    if apart(&a.nodes[0].bounds, &b.nodes[0].bounds) >= within {
        return None;
    }
    meeting(a, b).map(|(found, _)| found)
}

/// The shortest way between two shapes, and whether one is inside the other there. Solids are in one
/// piece each.
pub(crate) fn meeting(a: &Shape, b: &Shape) -> Option<(Nearest, bool)> {
    let mut found = None;
    search(
        a,
        b,
        f64::INFINITY,
        |_, _| true,
        |on_a, on_b, p, q| {
            let distance = if p.dist(q) < 1e-12 { 0.0 } else { p.dist(q) };
            found = Some((distance, on_a, on_b, p, q));
            // Once they touch there is nothing nearer. A hair less than what was found, because equally
            // near places are found in any order.
            if distance == 0.0 { f64::NEG_INFINITY } else { distance - 1e-14 * distance.max(1.0) }
        },
    );
    let (distance, on_a, on_b, p, q) = found?;
    // Nothing of either boundary is between the two points, so one of a boundary that is in the other
    // solid is on the inner side of what is nearest to it.
    let inside = |shape: &Shape, on: On, own: V3, other: V3| {
        shape.extent == Extent::Whole && distance > WELD && (other - own).dot(shape.outward(on, own)) < 0.0
    };
    let common = if inside(b, on_b, q, p) {
        Some(p)
    } else if inside(a, on_a, p, q) {
        Some(q)
    } else {
        None
    };
    Some(match common {
        Some(p) => (Nearest { distance: 0.0, points: [p, p] }, true),
        None => (Nearest { distance, points: [p, q] }, false),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::*;

    fn ends() -> Ends {
        Ends {
            start: "start".into(),
            end: "end".into(),
            ranks: [-1, 1],
            ways: Ways::RANKS,
            up: V3::ZERO,
            unknown: [false; 3],
        }
    }

    pub fn cuboid(min: V3, max: V3) -> Solid {
        let p = [v2(min.x, min.y), v2(max.x, min.y), v2(max.x, max.y), v2(min.x, max.y)];
        let sides = (0..4).map(|i| (Curve::Line { a: p[i], b: p[(i + 1) % 4] }, format!("l{i}").as_str().into()));
        let profile = Profile::new(vec![sides.collect()]);
        prism(&mut Registry::default(), &Frame::WORLD, &profile, min.z, max.z, 0.0, &ends()).unwrap()
    }

    pub fn rod(r: f64, from: f64, to: f64) -> Solid {
        rod_of(&mut Registry::default(), r, from, to)
    }

    fn rod_of(registry: &mut Registry, r: f64, from: f64, to: f64) -> Solid {
        let profile = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), r), "c".into())]]);
        prism(registry, &Frame::WORLD, &profile, from, to, 0.0, &ends()).unwrap()
    }

    /// What an outline in the plane of radius and height makes when it is turned round the z axis.
    fn turned(registry: &mut Registry, outline: Loop<Curve>) -> Solid {
        revolve(registry, &Frame::WORLD, &Profile::new(vec![outline]), 0.0, TAU, &ends()).unwrap()
    }

    pub fn ball(r: f64) -> Solid {
        ball_of(&mut Registry::default(), r)
    }

    fn ball_of(registry: &mut Registry, r: f64) -> Solid {
        let arc = Curve::Arc { c: v2(0.0, 0.0), r, start: -PI / 2.0, sweep: PI };
        turned(registry, vec![(arc, "arc".into()), (Curve::Line { a: v2(0.0, r), b: v2(0.0, -r) }, "axis".into())])
    }

    pub fn ring(registry: &mut Registry, major: f64, minor: f64) -> Solid {
        turned(registry, vec![(Curve::circle(v2(major, 0.0), minor), "c".into())])
    }

    /// Its tip is `height` above the middle of its base.
    pub fn cone(registry: &mut Registry, r: f64, height: f64) -> Solid {
        let p = [v2(0.0, 0.0), v2(r, 0.0), v2(0.0, height)];
        let sides = (0..3).map(|i| (Curve::Line { a: p[i], b: p[(i + 1) % 3] }, format!("l{i}").as_str().into()));
        turned(registry, sides.collect())
    }

    /// Shapes with every kind of face and edge, their circles divided into this many facets.
    fn mixed(turn: usize) -> [Solid; 7] {
        let registry = &mut Registry::dividing(turn);
        let slab = cuboid(v3(-2.0, -2.0, 0.0), v3(2.0, 2.0, 1.0));
        let plate = combine(&slab, &at(&rod_of(registry, 0.7, -1.0, 2.0), 0.6, 0.4, 0.0), Op::Difference).unwrap();
        let plate = combine(&plate, &at(&ball_of(registry, 0.8), -1.0, -1.0, 1.0), Op::Difference).unwrap();
        let (one, two) = (rod_of(registry, 0.6, -2.0, 2.0), rod_of(registry, 0.5, -2.0, 2.0));
        let cross = combine(&tilted(&one, V3::X, 1.3), &two, Op::Union).unwrap();
        let [twist, vase] = crate::free_tests::lofts(registry).map(|solid| at(&solid, 0.0, 0.0, -1.5));
        let vase = combine(&vase, &tilted(&rod_of(registry, 0.3, -9.0, 9.0), V3::Y, 1.4), Op::Difference).unwrap();
        [plate, cross, ring(registry, 1.5, 0.4), cone(registry, 1.0, 2.0), ball_of(registry, 1.0), twist, vase]
    }

    pub fn at(solid: &Solid, x: f64, y: f64, z: f64) -> Solid {
        solid.moved(&Frame::translation(v3(x, y, z)))
    }

    pub fn tilted(solid: &Solid, axis: V3, angle: f64) -> Solid {
        solid.moved(&Frame::rotation(V3::ZERO, axis, angle))
    }

    fn whole(solid: &Solid) -> Shape {
        Shape::new(Arc::new(Brep::of(solid)), Extent::Whole)
    }

    /// What two have in common: `Some(None)` if they overlap by too little to say how much.
    pub fn common(a: &Solid, b: &Solid) -> Option<Option<f64>> {
        match overlap(&whole(a), &whole(b), [a, b]).unwrap() {
            Overlap::Nothing => None,
            Overlap::Part(part) => Some(Some(part.volume)),
            Overlap::Thin => Some(None),
        }
    }

    pub fn far(a: &Solid, b: &Solid) -> Nearest {
        nearest(&whole(a), &whole(b), f64::INFINITY).unwrap()
    }

    /// The same whichever comes first, and wherever the two stand together. The points are as far apart
    /// as it says.
    #[track_caller]
    fn check(a: &Solid, b: &Solid, wanted: f64) -> Nearest {
        let there = Frame::rotation(v3(3.0, -1.0, 2.0), v3(0.3, 1.0, -0.5), 1.1);
        for (one, two) in [(a, b), (b, a), (&a.moved(&there), &b.moved(&there))] {
            let n = far(one, two);
            assert!((n.distance - wanted).abs() < 1e-11, "{} is not {wanted}", n.distance);
            assert!((n.points[0].dist(n.points[1]) - n.distance).abs() < 1e-12);
        }
        far(a, b)
    }

    #[test]
    fn distances_that_can_be_worked_out_by_hand() {
        let (unit, tower) = (cuboid(V3::ZERO, v3(1.0, 1.0, 1.0)), rod(1.0, 0.0, 5.0));
        // Side by side, corner to corner, and an edge across an edge.
        check(&unit, &at(&unit, 3.0, 0.4, 0.2), 2.0);
        check(&unit, &at(&unit, 2.0, 3.0, 3.0), 3.0);
        let roof = at(&tilted(&cuboid(v3(-1.0, -3.0, -1.0), v3(1.0, 3.0, 1.0)), V3::Y, PI / 4.0), 0.0, 0.0, 4.0);
        let ridge = tilted(&cuboid(v3(-1.0, -3.0, -1.0), v3(1.0, 3.0, 1.0)), V3::Y, PI / 4.0);
        check(&tilted(&ridge, V3::Z, 0.9), &roof, 4.0 - 2.0 * 2f64.sqrt());
        // A corner over a face.
        let corner = tilted(&tilted(&unit, V3::Z, PI / 4.0), V3::Y, -(0.5f64.sqrt()).atan());
        let low = Brep::of(&corner).bounds.min.z;
        check(&at(&corner, 0.0, 0.0, 0.7 - low), &cuboid(v3(-4.0, -4.0, -1.0), v3(4.0, 4.0, 0.0)), 0.7);

        check(&ball(1.0), &at(&ball(0.5), 2.0, 1.0, 2.0), 1.5);
        let n = check(&at(&ball(1.0), 0.3, 0.2, 2.5), &cuboid(v3(-4.0, -4.0, -1.0), v3(4.0, 4.0, 0.0)), 1.5);
        assert!(n.points[0].dist(v3(0.3, 0.2, 1.5)) < 1e-7);
        // A cylinder beside a plane, beside another and across it.
        check(&tower, &cuboid(v3(1.25, -2.0, 1.0), v3(2.0, 2.0, 2.0)), 0.25);
        check(&tower, &at(&rod(0.5, -1.0, 9.0), 1.5, 2.0, 0.0), 1.0);
        check(&tower, &at(&tilted(&rod(0.5, -4.0, 4.0), V3::X, 1.2), 1.75, 0.3, 2.0), 0.25);
        // A rim over a face it is tilted to, and over a rim.
        let leaning = Brep::of(&tilted(&tower, V3::X, 0.4)).bounds.min.z;
        assert!((leaning + 0.4f64.sin()).abs() < 1e-12);
        let floor = cuboid(v3(-6.0, -6.0, -4.0), v3(6.0, 6.0, -3.0));
        check(&tilted(&tower, V3::X, 0.4), &floor, 3.0 - 0.4f64.sin());
        check(&tower, &at(&rod(0.5, 0.0, 1.0), 4.5, 0.0, 9.0), 5.0);
        // The tip of a cone, and its side.
        check(&cone(&mut Registry::default(), 1.0, 2.0), &at(&ball(1.0), 0.0, 0.0, 4.0), 1.0);
        let side = (v2(3.0, 2.0) - v2(1.0, 0.0)).dot(v2(2.0, 1.0)) / 5f64.sqrt();
        check(
            &cone(&mut Registry::default(), 1.0, 2.0),
            &at(&ball(0.5), 3.0, 0.0, 1.0),
            (side - 1.0 / 5f64.sqrt()) - 0.5,
        );
    }

    #[test]
    fn a_torus() {
        let donut = ring(&mut Registry::default(), 3.0, 0.5);
        check(&donut, &at(&ball(0.25), 0.0, 3.0, 2.0), 1.25);
        check(&donut, &rod(1.0, -2.0, 2.0), 1.5);
        check(&donut, &cuboid(v3(-5.0, -5.0, -2.0), v3(5.0, 5.0, -1.0)), 0.5);
        // Two links of a chain: each ring goes through the middle of the other.
        let link = at(&tilted(&donut, V3::X, PI / 2.0), 3.0, 0.0, 0.0);
        check(&donut, &link, 2.0);
    }

    #[test]
    fn one_inside_the_other() {
        let shell = combine(
            &cuboid(V3::ZERO, v3(5.0, 5.0, 5.0)),
            &cuboid(v3(1.0, 1.0, 1.0), v3(4.0, 4.0, 4.0)),
            Op::Difference,
        );
        let shell = shell.unwrap();
        check(&shell, &at(&ball(1.0), 2.5, 2.5, 2.2), 0.2);
        assert_eq!(common(&shell, &at(&ball(1.0), 2.5, 2.5, 2.2)), None);
        // In the material it has no way out, though the surfaces are apart.
        let deep = cuboid(v3(0.2, 0.2, 0.2), v3(0.6, 0.6, 0.6));
        check(&shell, &deep, 0.0);
        assert!((common(&shell, &deep).unwrap().unwrap() - 0.064).abs() < 1e-12);

        // A shaft in a bore, turned so that the facets of the two are not in line.
        let bored =
            combine(&cuboid(v3(-2.0, -2.0, 0.0), v3(2.0, 2.0, 3.0)), &rod(1.0, -1.0, 4.0), Op::Difference).unwrap();
        for turn in [0.0, 0.01, PI / 72.0, 0.5] {
            for gap in [0.2, 0.001, 0.0005, 1e-5] {
                let shaft = tilted(&rod(1.0 - gap, 0.5, 2.5), V3::Z, turn);
                check(&bored, &shaft, gap);
                assert_eq!(common(&bored, &shaft), None);
                assert_eq!(common(&bored, &at(&shaft, 0.0, 0.0, 9.0)), None);
            }
            let tight = tilted(&rod(1.0, 0.5, 2.5), V3::Z, turn);
            check(&bored, &tight, 0.0);
            assert_eq!(common(&bored, &tight), None, "{turn}");
        }
        // One that stands on the floor of a blind bore touches there, and nowhere overlaps.
        let blind =
            combine(&cuboid(v3(-2.0, -2.0, 0.0), v3(2.0, 2.0, 3.0)), &rod(1.0, 1.0, 4.0), Op::Difference).unwrap();
        for gap in [0.2, 0.0005] {
            assert_eq!(common(&blind, &tilted(&rod(1.0 - gap, 1.0, 3.5), V3::Z, PI / 72.0)), None);
        }
    }

    /// Against points strewn over the exact faces: none of them may be closer than what is found. And
    /// the facets may not matter: with others the answer is the same.
    #[test]
    fn nothing_is_nearer() {
        let (shapes, coarser) = (mixed(72), mixed(44));
        let strewn = |solid: &Solid| -> Vec<V3> {
            let brep = Brep::of(solid);
            let mut out = Vec::new();
            for (t, facet) in brep.solid.triangles() {
                let [a, b, c] = t.map(|v| brep.solid.points[v as usize]);
                let surface = &brep.solid.faces[brep.solid.facets[facet as usize].face as usize].surface;
                let n = 2 + (a.dist(b).max(b.dist(c)).max(c.dist(a)) / 0.3) as usize;
                for i in 0..=n {
                    for j in 0..=n - i {
                        let (u, v) = (i as f64 / n as f64, j as f64 / n as f64);
                        out.push(surface.project(a + (b - a) * u + (c - a) * v));
                    }
                }
            }
            out
        };
        let mut seed = 7u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 8) / f64::from(1 << 24)
        };
        for (i, a) in shapes.iter().enumerate() {
            for (j, b) in shapes.iter().enumerate().skip(i) {
                for _ in 0..3 {
                    let turn =
                        Frame::rotation(V3::ZERO, v3(random() - 0.5, random() - 0.5, random() - 0.5), TAU * random());
                    let way = v3(random() - 0.5, random() - 0.5, random() - 0.5).unit() * (3.0 + 2.0 * random());
                    let place = Frame::translation(way).then(&turn);
                    let b = b.moved(&place);
                    let n = far(a, &b);
                    let other = far(&coarser[i], &coarser[j].moved(&place));
                    assert!((n.distance - other.distance).abs() < 1e-10, "{} and {}", n.distance, other.distance);
                    if n.distance == 0.0 {
                        continue;
                    }
                    // Only those that could be closer.
                    let close = |solid: &Solid, other: &Solid| {
                        let (box_of, mut points) = (other.bounds(), strewn(solid));
                        points.retain(|p| apart(&Bounds { min: *p, max: *p }, &box_of) < n.distance + 0.3);
                        points
                    };
                    let (p, q) = (close(a, &b), close(&b, a));
                    let least = p.iter().map(|p| q.iter().map(|q| p.dist(*q)).fold(f64::INFINITY, f64::min));
                    let least = least.fold(f64::INFINITY, f64::min);
                    // Points this dense come this near to it. Projecting can put one a chord's height past an edge.
                    assert!(n.distance < least + 2e-3 && n.distance > least - 0.2, "{} and {least}", n.distance);
                    let on = |solid: &Solid, p: V3| {
                        let shape = whole(solid);
                        (0..shape.brep.faces.len()).any(|f| shape.over(f, p))
                    };
                    assert!(on(a, n.points[0]) && on(&b, n.points[1]));
                }
            }
        }
    }
}
