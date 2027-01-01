//! Solids and surface bodies: shells of flat facets, closed or open, each facet belonging to a face that knows its
//! exact surface.

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use crate::arrange::{self, Region};
use crate::brep::Brep;
use crate::math::{Frame, V2, V3, WELD};
use crate::surface::{Flat, Surface, flatten};

/// A fast hasher for the small integer keys used here.
#[derive(Default)]
pub struct Fx(u64);

impl Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(u64::from(*b));
        }
    }
    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }
    fn write_i64(&mut self, n: i64) {
        self.write_u64(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

pub type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

/// Where a face came from: `f3:side:c2`, the side that curve `c2` swept in feature `f3`. It stays
/// with the face through every later operation, which is how a feature finds its faces and edges
/// again after a dimension changes.
pub type Label = Arc<str>;

#[derive(Clone, Debug)]
pub struct Face {
    pub surface: Surface,
    /// Whether the solid is on the side the surface's normal points to: true inside a hole.
    pub flip: bool,
    pub label: Label,
    /// An edge runs counter-clockwise round the face with the higher rank of the two it is
    /// between. Nothing but the direction of edges depends on it, and joints depend on that.
    pub rank: i32,
    /// Where a side face was swept to: along a line, or about an axis by the right hand. The
    /// edges between two sides run the same way. Zero where that is for the other side to say.
    pub run: V3,
    /// The plane a side face was swept from, as the end in it looks, and whether its edge there runs
    /// counter-clockwise round that end, whatever the ranks say. Only where [`crate::Ways`] settles that, or where it
    /// follows from the edge of another side.
    pub settled: Option<(Flat, bool)>,
    /// If it comes back into that plane, how to tell the two edges it has there apart.
    pub back: Option<Back>,
    /// Points where an edge of it ends though no other face meets there: round a sharp corner of a
    /// sweep Fusion has two halves of an ellipse.
    pub halves: Vec<V3>,
    /// The way y points in a sketch on it, as near as that can be in its plane, if it is flat. Zero
    /// where only the normal decides, see [`Face::sketch_y`]. A cut that turns the face round leaves it.
    /// Of a cylinder it is where Fusion begins to count angles, seen from the axis, or zero if that is
    /// not known.
    pub up: V3,
}

/// The edges of a side with the start and with the end of what it was swept from, where both are in one plane. A face
/// there can be a part of the two at once when something was joined, so its name does not tell which of them it is.
#[derive(Clone, Debug)]
pub struct Back {
    /// Along each of them, two points for every straight piece.
    pub start: Vec<V3>,
    pub end: Vec<V3>,
    /// Whether the one with the end runs counter-clockwise round that, as in Fusion unless it is reflected.
    pub left: bool,
}

impl Back {
    /// Whether an edge that goes through a point is the one with the end.
    pub(crate) fn is_end(&self, p: V3) -> bool {
        let far = |edge: &[V3]| {
            let to = |&[a, b]: &[V3; 2]| {
                let d = b - a;
                p.dist(a + d * ((p - a).dot(d) / d.dot(d)).clamp(0.0, 1.0))
            };
            edge.as_chunks().0.iter().map(to).fold(f64::MAX, f64::min)
        };
        far(&self.end) < far(&self.start)
    }
}

impl Face {
    pub fn new(surface: Surface, flip: bool, label: Label) -> Face {
        Face {
            surface,
            flip,
            label,
            rank: 0,
            run: V3::ZERO,
            settled: None,
            back: None,
            halves: Vec::new(),
            up: V3::ZERO,
        }
    }

    /// The direction out of the solid at `p`.
    pub fn normal(&self, p: V3) -> V3 {
        let n = self.surface.normal(p);
        if self.flip { -n } else { n }
    }

    /// As [`Solid::moved`] moves it.
    fn moved(&self, by: &Frame) -> Face {
        let mirrored = by.is_mirrored();
        let halves = self.halves.iter().map(|&p| by.point(p)).collect();
        let settled = self
            .settled
            .map(|(flat, left)| (Flat::through(by.point(flat.n * flat.d), by.dir(flat.n)), left != mirrored));
        let points = |edge: &[V3]| edge.iter().map(|&p| by.point(p)).collect();
        let back = self.back.as_ref().map(|back| Back {
            start: points(&back.start),
            end: points(&back.end),
            left: back.left != mirrored,
        });
        // Fusion turns or reflects the x axis of a sketch on it, and y follows from that.
        let up = match self.surface {
            Surface::Plane { n, .. } => by.dir(self.sketch_y(n)) * if mirrored { -1.0 } else { 1.0 },
            _ => by.dir(self.up),
        };
        Face {
            surface: self.surface.moved(by),
            rank: if mirrored { -self.rank } else { self.rank },
            run: by.dir(self.run),
            settled,
            back,
            halves,
            up,
            ..self.clone()
        }
    }

    /// The way y points in a sketch on it, leaned into its plane.
    pub fn sketch_y(&self, n: V3) -> V3 {
        if self.up.cross(n).len() > 1e-9 { self.up } else { Face::usual_y(n) }
    }

    /// The way y points in a sketch with nothing else than its normal to go by: that is the world's y, or its x
    /// where the normal is less than 30 degrees from y.
    pub fn usual_y(n: V3) -> V3 {
        if n.y.abs() > 0.75f64.sqrt() { V3::X } else { V3::Y }
    }
}

/// One flat piece of a face. Loops run counter-clockwise seen from outside, holes clockwise.
#[derive(Clone, Debug)]
pub struct Facet {
    pub flat: Flat,
    pub loops: Vec<Vec<u32>>,
    pub face: u32,
    /// On a free-form surface, the parameters of the middle of the facet this one is a piece of. They
    /// say on which side of a seam it is, however close to it. Zero on the others.
    pub at: V2,
}

impl Facet {
    pub fn new(flat: Flat, loops: Vec<Vec<u32>>, face: u32) -> Facet {
        Facet { flat, loops, face, at: V2 { x: 0.0, y: 0.0 } }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Solid {
    pub points: Vec<V3>,
    pub facets: Vec<Facet>,
    pub faces: Vec<Face>,
    /// What a body of surfaces has besides: its faces hold nothing, whether they close or not.
    pub open: Option<Box<Rims>>,
}

/// Where the faces of a surface body end with nothing on the other side.
#[derive(Clone, Debug, Default)]
pub struct Rims {
    /// What they end at: the plane they were swept from, say, or the face that was taken away there. The edge is
    /// where the two meet and has its name, its curve and its direction from both, as one between two faces has.
    pub beyond: Vec<Face>,
    /// Which of those a side of a facet ends at, by its points, the lower number first.
    pub sides: BTreeMap<(u32, u32), u32>,
}

/// What a modelling operation could not do.
#[derive(Clone, Debug, PartialEq)]
pub enum KernelError {
    /// This kernel has no way to do it, though Fusion might.
    Unsupported(String),
    /// It cannot be done with these dimensions.
    Impossible(String),
    /// The result did not close up. Never handed on as a solid.
    Broken(String),
}

impl std::fmt::Display for KernelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KernelError::Unsupported(m) | KernelError::Impossible(m) | KernelError::Broken(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for KernelError {}

pub type Result<T> = std::result::Result<T, KernelError>;

/// Points, each kept once however often it is computed.
#[derive(Default)]
pub struct Pool {
    pub points: Vec<V3>,
    /// The first and the last point of each cell, and for each point the next one in its cell.
    cells: FxMap<(i64, i64, i64), (u32, u32)>,
    next: Vec<u32>,
}

const CELL: f64 = WELD * 8.0;

impl Pool {
    pub fn add(&mut self, p: V3) -> u32 {
        let cell = |v: f64| (v / CELL).floor() as i64;
        let span = |v: f64| cell(v - WELD)..=cell(v + WELD);
        for i in span(p.x) {
            for j in span(p.y) {
                for k in span(p.z) {
                    let mut id = self.cells.get(&(i, j, k)).map_or(u32::MAX, |(first, _)| *first);
                    while id != u32::MAX {
                        if self.points[id as usize].dist(p) <= WELD {
                            return id;
                        }
                        id = self.next[id as usize];
                    }
                }
            }
        }
        let id = self.points.len() as u32;
        self.points.push(p);
        self.next.push(u32::MAX);
        let ends = self.cells.entry((cell(p.x), cell(p.y), cell(p.z))).or_insert((id, id));
        if ends.1 != id {
            self.next[ends.1 as usize] = id;
            ends.1 = id;
        }
        id
    }
}

pub fn edges_of(loops: &[Vec<u32>]) -> impl Iterator<Item = (u32, u32)> + '_ {
    loops.iter().flat_map(|points| (0..points.len()).map(move |i| (points[i], points[(i + 1) % points.len()])))
}

pub fn edge_key(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: V3,
    pub max: V3,
}

impl Bounds {
    pub const EMPTY: Bounds = Bounds {
        min: V3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY },
        max: V3 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY, z: f64::NEG_INFINITY },
    };

    pub fn of(points: impl Iterator<Item = V3>) -> Bounds {
        points.fold(Bounds::EMPTY, |b, p| Bounds { min: b.min.min(p), max: b.max.max(p) })
    }

    pub fn join(&self, o: &Bounds) -> Bounds {
        Bounds { min: self.min.min(o.min), max: self.max.max(o.max) }
    }

    pub fn touches(&self, o: &Bounds, slack: f64) -> bool {
        self.min.x <= o.max.x + slack
            && o.min.x <= self.max.x + slack
            && self.min.y <= o.max.y + slack
            && o.min.y <= self.max.y + slack
            && self.min.z <= o.max.z + slack
            && o.min.z <= self.max.z + slack
    }

    pub fn size(&self) -> f64 {
        if self.min.x > self.max.x { 0.0 } else { self.min.dist(self.max) }
    }

    pub fn centre(&self) -> V3 {
        (self.min + self.max) * 0.5
    }
}

impl Solid {
    pub fn is_empty(&self) -> bool {
        self.facets.is_empty()
    }

    /// About how many bytes of memory it takes. Most facets have one loop of four points.
    pub fn size(&self) -> usize {
        let loops = size_of::<Vec<u32>>() + 4 * size_of::<u32>();
        self.points.len() * size_of::<V3>()
            + self.facets.len() * (size_of::<Facet>() + loops)
            + self.faces.len() * size_of::<Face>()
    }

    pub fn bounds(&self) -> Bounds {
        Bounds::of(self.facets.iter().flat_map(|f| &f.loops[0]).map(|&v| self.points[v as usize]))
    }

    pub fn facet_bounds(&self, facet: &Facet) -> Bounds {
        Bounds::of(facet.loops[0].iter().map(|&v| self.points[v as usize]))
    }

    /// The facets as triangles, each with the facet it is of. They share points the way the
    /// facets do, so the mesh is closed when the solid is.
    pub fn triangles(&self) -> Vec<([u32; 3], u32)> {
        let mut out = self.cut_up();
        // Two facets with three corners in common can both cut off that corner. The two triangles lie on
        // each other with nothing between them, and their edges would each be there four times.
        let lowest_first = |[a, b, c]: [u32; 3]| match a.min(b).min(c) {
            low if low == a => [a, b, c],
            low if low == b => [b, c, a],
            _ => [c, a, b],
        };
        const NONE: usize = usize::MAX;
        // The last triangle with each point as its lowest, and for each triangle the one before it.
        let (mut last, mut before) = (vec![NONE; self.points.len()], vec![NONE; out.len()]);
        let mut gone = vec![false; out.len()];
        for i in 0..out.len() {
            let [a, b, c] = lowest_first(out[i].0);
            let mut other = last[a as usize];
            while other != NONE && (gone[other] || lowest_first(out[other].0) != [a, c, b]) {
                other = before[other];
            }
            if other != NONE {
                (gone[i], gone[other]) = (true, true);
            } else {
                before[i] = std::mem::replace(&mut last[a as usize], i);
            }
        }
        let mut gone = gone.into_iter();
        out.retain(|_| gone.next() != Some(true));
        out
    }

    /// Every facet as triangles, each with the facet it is of.
    fn cut_up(&self) -> Vec<([u32; 3], u32)> {
        let mut out = Vec::with_capacity(self.facets.len() * 2);
        for (i, facet) in self.facets.iter().enumerate() {
            if let [ring] = &facet.loops[..]
                && let [a, b, c] = ring[..]
            {
                out.push(([a, b, c], i as u32));
                continue;
            }
            let axes = facet.flat.axes();
            let numbers: Vec<u32> = facet.loops.iter().flatten().copied().collect();
            let points: Vec<V2> = numbers.iter().map(|p| flatten(axes, self.points[*p as usize])).collect();
            let mut start = 0;
            let mut loops: Vec<Vec<u32>> = Vec::new();
            for ring in &facet.loops {
                loops.push((start..start + ring.len() as u32).collect());
                start += ring.len() as u32;
            }
            let area = |l: &Vec<u32>| crate::arrange::signed_area(l.iter().map(|&v| points[v as usize]));
            let Some(outer) = (0..loops.len()).max_by(|&a, &b| area(&loops[a]).total_cmp(&area(&loops[b]))) else {
                continue;
            };
            let outer = loops.remove(outer);
            let region = crate::arrange::Region { outer, holes: loops };
            let triangles = crate::arrange::triangulate(&points, &region);
            out.extend(triangles.into_iter().map(|t| (t.map(|v| numbers[v as usize]), i as u32)));
        }
        out
    }

    /// The volume of the facets, not of the exact shape.
    pub fn facet_volume(&self) -> f64 {
        // From a corner of it: far from the origin, rounding is more than a small volume.
        let base = self.facets.first().map_or(V3::ZERO, |f| self.points[f.loops[0][0] as usize]);
        let at = |v: u32| self.points[v as usize] - base;
        let mut six = 0.0;
        for facet in &self.facets {
            for points in &facet.loops {
                let a = at(points[0]);
                for w in points[1..].windows(2) {
                    six += a.dot(at(w[0]).cross(at(w[1])));
                }
            }
        }
        six / 6.0
    }

    /// Moved by a frame read as a transform; a reflection turns the facets to stay outside out.
    pub fn moved(&self, by: &Frame) -> Solid {
        let mirrored = by.is_mirrored();
        Solid {
            points: self.points.iter().map(|&p| by.point(p)).collect(),
            facets: self
                .facets
                .iter()
                .map(|f| {
                    let n = by.dir(f.flat.n);
                    let on = by.point(f.flat.n * f.flat.d);
                    let mut loops = f.loops.clone();
                    if mirrored {
                        loops.iter_mut().for_each(|l| l.reverse());
                    }
                    let mut at = f.at;
                    if let Some(s) = self.faces[f.face as usize].surface.free().filter(|_| mirrored) {
                        // The surface is turned round too.
                        at.x = s.range(0).0 + s.range(0).1 - at.x;
                    }
                    Facet { flat: Flat { n, d: n.dot(on) }, loops, face: f.face, at }
                })
                .collect(),
            faces: self.faces.iter().map(|f| f.moved(by)).collect(),
            open: self.open.as_ref().map(|rims| {
                let beyond = rims.beyond.iter().map(|f| f.moved(by)).collect();
                Box::new(Rims { beyond, sides: rims.sides.clone() })
            }),
        }
    }

    /// How many turns the shell makes round `p`: 1 inside, 0 outside.
    pub fn winding(&self, p: V3) -> f64 {
        let mut total = 0.0;
        for facet in &self.facets {
            // Seen edge on, a facet covers nothing; its triangles would each say "half of
            // everything" with a sign that is down to rounding.
            if facet.flat.dist(p).abs() < 1e-9 {
                continue;
            }
            for points in &facet.loops {
                let a = self.points[points[0] as usize] - p;
                let la = a.len();
                let mut b = self.points[points[1] as usize] - p;
                let mut lb = b.len();
                for &v in &points[2..] {
                    let c = self.points[v as usize] - p;
                    let lc = c.len();
                    let top = a.dot(b.cross(c));
                    let bottom = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
                    total += top.atan2(bottom);
                    (b, lb) = (c, lc);
                }
            }
        }
        total / std::f64::consts::TAU
    }

    pub fn contains(&self, p: V3) -> bool {
        self.open.is_none() && self.winding(p) > 0.5
    }

    /// Puts two solids that do not touch into one.
    pub fn beside(mut self, other: &Solid) -> Solid {
        let (points, faces) = (self.points.len() as u32, self.faces.len() as u32);
        if let Some(theirs) = &other.open {
            let own = self.open.get_or_insert_default();
            let beyond = own.beyond.len() as u32;
            own.beyond.extend_from_slice(&theirs.beyond);
            own.sides.extend(theirs.sides.iter().map(|(&(a, b), at)| ((a + points, b + points), at + beyond)));
        }
        self.points.extend_from_slice(&other.points);
        self.faces.extend_from_slice(&other.faces);
        self.facets.extend(other.facets.iter().map(|f| Facet {
            flat: f.flat,
            loops: f.loops.iter().map(|l| l.iter().map(|v| v + points).collect()).collect(),
            face: f.face + faces,
            at: f.at,
        }));
        self
    }

    /// Checks that every edge has exactly one facet on each side, or ends where that is known of a surface body.
    pub fn check(&self) -> Result<()> {
        let mut sides: FxMap<(u32, u32), (i32, u32)> = FxMap::default();
        for facet in &self.facets {
            for (a, b) in edges_of(&facet.loops) {
                let entry = sides.entry(edge_key(a, b)).or_default();
                entry.0 += if a < b { 1 } else { -1 };
                entry.1 += 1;
            }
        }
        if let Some(rims) = &self.open {
            let ends = sides.iter().filter(|(_, (_, count))| *count == 1);
            let known = ends.clone().all(|(side, _)| rims.sides.contains_key(side));
            if !known || ends.count() != rims.sides.len() {
                return Err(KernelError::Broken("A surface ends where nothing says so.".into()));
            }
            if sides.values().any(|side| *side != (0, 2) && side.1 != 1) {
                return Err(KernelError::Unsupported("A surface body with more than two faces at an edge".into()));
            }
            return Ok(());
        }
        let open = sides.values().filter(|(sum, _)| *sum != 0).count();
        if open > 0 {
            return Err(KernelError::Broken(format!("The solid does not close: {open} open edges.")));
        }
        if sides.values().any(|(_, count)| *count != 2) {
            return Err(KernelError::Impossible(
                "The solid would touch itself along an edge, which leaves no thickness there.".into(),
            ));
        }
        Ok(())
    }

    /// The separate lumps, each with the cavities inside it.
    pub fn lumps(&self) -> Vec<Solid> {
        self.parted().unwrap_or_else(|| vec![self.clone()])
    }

    /// The same, or None if the solid is a single shell and so its own only lump.
    pub fn parted(&self) -> Option<Vec<Solid>> {
        let mut sets = Sets::new(self.facets.len());
        let mut first: FxMap<(u32, u32), u32> = FxMap::default();
        for (i, facet) in self.facets.iter().enumerate() {
            for (a, b) in edges_of(&facet.loops) {
                match first.get(&edge_key(a, b)) {
                    Some(&other) => sets.join(i as u32, other),
                    None => {
                        first.insert(edge_key(a, b), i as u32);
                    }
                }
            }
        }
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut places: FxMap<u32, usize> = FxMap::default();
        for i in 0..self.facets.len() {
            let at = *places.entry(sets.find(i as u32)).or_insert(groups.len());
            if at == groups.len() {
                groups.push(Vec::new());
            }
            groups[at].push(i);
        }
        if groups.len() == 1 {
            return None;
        }
        let mut ids = self.no_ids();
        let mut shells: Vec<Solid> = groups
            .into_iter()
            .map(|members| self.with_only(members.into_iter().map(|i| self.facets[i].clone()), &mut ids))
            .collect();
        if self.open.is_some() {
            return Some(shells);
        }
        // Two or three flat facets lie on one another, left where faces nearly met. They hold something
        // only if one of the faces is round.
        shells.retain(|shell| shell.facets.len() > 3 || Brep::of(shell).volume > 1e-12);
        let (mut outer, cavities): (Vec<Solid>, Vec<Solid>) = shells.into_iter().partition(|s| s.facet_volume() > 0.0);
        for cavity in cavities {
            let p = cavity.points[cavity.facets[0].loops[0][0] as usize];
            let owner = outer
                .iter()
                .enumerate()
                .filter(|(_, o)| o.contains(p))
                .min_by(|a, b| a.1.facet_volume().total_cmp(&b.1.facet_volume()))
                .map(|(i, _)| i);
            if let Some(i) = owner {
                let joined = std::mem::take(&mut outer[i]).beside(&cavity);
                outer[i] = joined;
            }
        }
        Some(outer)
    }

    /// Drops the points and faces no facet uses.
    pub fn compact(mut self) -> Solid {
        let facets = std::mem::take(&mut self.facets);
        self.with_only(facets.into_iter(), &mut self.no_ids())
    }

    /// For [`Solid::with_only`]: the new numbers of the points and of the faces.
    fn no_ids(&self) -> [Vec<u32>; 2] {
        [vec![u32::MAX; self.points.len()], vec![u32::MAX; self.faces.len()]]
    }

    /// A solid of some facets, with the points and faces they use. Leaves `ids` as they were, so that
    /// a small part of a large solid takes little time.
    fn with_only(&self, facets: impl Iterator<Item = Facet>, ids: &mut [Vec<u32>; 2]) -> Solid {
        let [point_ids, face_ids] = ids;
        let (mut points, mut faces) = (Vec::new(), Vec::new());
        let number = |ids: &mut [u32], used: &mut Vec<u32>, old: &mut u32| {
            let id = &mut ids[*old as usize];
            if *id == u32::MAX {
                *id = used.len() as u32;
                used.push(*old);
            }
            *old = *id;
        };
        let mut out = Solid::default();
        let (mut beyond, mut sides) = (Vec::new(), BTreeMap::new());
        let mut beyond_ids = vec![u32::MAX; self.open.as_ref().map_or(0, |rims| rims.beyond.len())];
        for mut facet in facets {
            let rims: Vec<Option<u32>> = match &self.open {
                Some(rims) => edges_of(&facet.loops).map(|(a, b)| rims.sides.get(&edge_key(a, b)).copied()).collect(),
                None => Vec::new(),
            };
            facet.loops.iter_mut().flatten().for_each(|v| number(point_ids, &mut points, v));
            number(face_ids, &mut faces, &mut facet.face);
            for ((a, b), rim) in edges_of(&facet.loops).zip(rims) {
                if let Some(mut rim) = rim {
                    number(&mut beyond_ids, &mut beyond, &mut rim);
                    sides.insert(edge_key(a, b), rim);
                }
            }
            out.facets.push(facet);
        }
        out.points = points.iter().map(|&v| self.points[v as usize]).collect();
        out.faces = faces.iter().map(|&f| self.faces[f as usize].clone()).collect();
        out.open = self.open.as_ref().map(|rims| {
            Box::new(Rims { beyond: beyond.iter().map(|&f| rims.beyond[f as usize].clone()).collect(), sides })
        });
        points.iter().for_each(|&v| point_ids[v as usize] = u32::MAX);
        faces.iter().for_each(|&f| face_ids[f as usize] = u32::MAX);
        out
    }

    /// Joins neighbouring facets that lie in one plane of one face, then drops the points left in
    /// the middle of straight edges.
    pub fn dissolve(mut self) -> Solid {
        if let Some(mut sets) = self.level_neighbours() {
            let mut groups: FxMap<u32, Vec<u32>> = FxMap::default();
            for i in 0..self.facets.len() as u32 {
                groups.entry(sets.find(i)).or_default().push(i);
            }
            let mut roots: Vec<u32> = groups.keys().copied().collect();
            roots.sort_unstable();
            let mut facets = Vec::with_capacity(roots.len());
            for root in roots {
                let members = &groups[&root];
                let facet = &self.facets[root as usize];
                if members.len() == 1 {
                    facets.push(facet.clone());
                    continue;
                }
                let inner: std::collections::HashSet<(u32, u32), BuildHasherDefault<Fx>> =
                    members.iter().flat_map(|&m| edges_of(&self.facets[m as usize].loops)).collect();
                let border: Vec<(u32, u32)> =
                    inner.iter().copied().filter(|&(a, b)| !inner.contains(&(b, a))).collect();
                for region in bounded(&self.points, &facet.flat, &border) {
                    let mut loops = vec![region.outer];
                    loops.extend(region.holes);
                    facets.push(Facet { loops, ..facet.clone() });
                }
            }
            self.facets = facets;
        }
        self.straighten();
        self.compact()
    }

    /// Which neighbouring facets lie in one plane of one face, if any do.
    pub fn level_neighbours(&self) -> Option<Sets> {
        let mut sets = Sets::new(self.facets.len());
        let mut side: FxMap<(u32, u32), u32> = FxMap::default();
        for (i, facet) in self.facets.iter().enumerate() {
            for (a, b) in edges_of(&facet.loops) {
                side.insert((a, b), i as u32);
            }
        }
        let mut any = false;
        for (i, facet) in self.facets.iter().enumerate() {
            for (a, b) in edges_of(&facet.loops) {
                let Some(&j) = side.get(&(b, a)) else { continue };
                let other = &self.facets[j as usize];
                if j as usize > i
                    && other.face == facet.face
                    && other.at == facet.at
                    && other.flat.n.dist(facet.flat.n) < 1e-8
                    && (other.flat.d - facet.flat.d).abs() < 1e-7
                {
                    sets.join(i as u32, j);
                    any = true;
                }
            }
        }
        any.then_some(sets)
    }

    /// Gives every facet whose points have left its plane the plane they are in now. Where they are in
    /// none, it becomes triangles, which have planes of their own.
    pub fn unbent(mut self) -> Solid {
        let on = |flat: &Flat, f: &Facet| {
            f.loops.iter().flatten().all(|&v| flat.dist(self.points[v as usize]).abs() <= 1e-7)
        };
        let mut bent = vec![false; self.facets.len()];
        let mut facets = std::mem::take(&mut self.facets);
        for (facet, bent) in facets.iter_mut().zip(&mut bent).filter(|(f, _)| !on(&f.flat, f)) {
            let first = self.points[facet.loops[0][0] as usize];
            let at = |v: u32| self.points[v as usize] - first;
            let n = edges_of(&facet.loops).fold(V3::ZERO, |sum, (a, b)| sum + at(a).cross(at(b)));
            let flat = if n.len() > 1e-12 { Flat::through(first, n) } else { facet.flat };
            *bent = !on(&flat, facet);
            facet.flat = if *bent { facet.flat } else { flat };
        }
        self.facets = facets;
        let mut pieces = Vec::new();
        for (t, i) in self.cut_up().into_iter().filter(|(_, i)| bent[*i as usize]) {
            let ([a, b, c], old) = (t.map(|v| self.points[v as usize]), &self.facets[i as usize]);
            let n = (b - a).cross(c - a);
            let flat = if n.len() > 1e-12 { Flat::through(a, n) } else { old.flat };
            pieces.push(Facet { flat, loops: vec![t.to_vec()], ..old.clone() });
        }
        let mut whole = bent.iter().map(|bent| !bent);
        self.facets.retain(|_| whole.next().unwrap_or(true));
        self.facets.append(&mut pieces);
        self
    }

    fn straighten(&mut self) {
        // The neighbours of each point over all edges: a point with exactly two, in line with
        // them, bounds nothing.
        let mut ends: Vec<[u32; 3]> = vec![[u32::MAX; 3]; self.points.len()];
        for facet in &self.facets {
            for (a, b) in edges_of(&facet.loops) {
                for (p, q) in [(a, b), (b, a)] {
                    let list = &mut ends[p as usize];
                    if !list.contains(&q)
                        && let Some(slot) = list.iter_mut().find(|slot| **slot == u32::MAX)
                    {
                        *slot = q;
                    }
                }
            }
        }
        let drop: Vec<bool> = ends
            .iter()
            .enumerate()
            .map(|(p, list)| {
                let rim = |q: u32| self.open.as_ref().and_then(|rims| rims.sides.get(&edge_key(p as u32, q)));
                list[1] != u32::MAX && list[2] == u32::MAX && rim(list[0]) == rim(list[1]) && {
                    let (p, a, b) = (self.points[p], self.points[list[0] as usize], self.points[list[1] as usize]);
                    let d = (b - a).unit();
                    let off = p - a;
                    (off - d * d.dot(off)).len() < 1e-9 && (p - a).dot(p - b) < 0.0
                }
            })
            .collect();
        if drop.iter().any(|d| *d) {
            if let Some(rims) = &mut self.open {
                let was = std::mem::take(&mut rims.sides);
                for points in self.facets.iter().flat_map(|f| &f.loops) {
                    let kept: Vec<usize> = (0..points.len()).filter(|&i| !drop[points[i] as usize]).collect();
                    for (k, &i) in kept.iter().enumerate() {
                        let (a, next) = (points[i], points[(i + 1) % points.len()]);
                        if let Some(&rim) = was.get(&edge_key(a, next)) {
                            rims.sides.insert(edge_key(a, points[kept[(k + 1) % kept.len()]]), rim);
                        }
                    }
                }
            }
            for points in self.facets.iter_mut().flat_map(|f| &mut f.loops) {
                points.retain(|&v| !drop[v as usize]);
            }
            for facet in &mut self.facets {
                facet.loops.retain(|l| l.len() > 2);
            }
            self.facets.retain(|f| !f.loops.is_empty());
        }
    }
}

/// The regions that directed boundary edges enclose on their left.
pub fn bounded(points: &[V3], flat: &Flat, border: &[(u32, u32)]) -> Vec<Region> {
    let axes = flat.axes();
    let mut ids: FxMap<u32, u32> = FxMap::default();
    let mut global: Vec<u32> = Vec::new();
    let mut local: Vec<V2> = Vec::new();
    let mut id = |v: u32| {
        *ids.entry(v).or_insert_with(|| {
            global.push(v);
            local.push(flatten(axes, points[v as usize]));
            global.len() as u32 - 1
        })
    };
    let directed: std::collections::HashSet<(u32, u32), BuildHasherDefault<Fx>> =
        border.iter().map(|&(a, b)| (id(a), id(b))).collect();
    let mut segments: Vec<(u32, u32)> = directed.iter().map(|&(a, b)| edge_key(a, b)).collect();
    segments.sort_unstable();
    segments.dedup();
    let mut found = arrange::regions(&local, &segments);
    found.retain(|r| {
        let n = r.outer.len();
        (0..n).any(|i| directed.contains(&(r.outer[i], r.outer[(i + 1) % n])))
    });
    for region in &mut found {
        for v in region.outer.iter_mut().chain(region.holes.iter_mut().flatten()) {
            *v = global[*v as usize];
        }
    }
    found
}

/// Union-find.
pub struct Sets(Vec<u32>);

impl Sets {
    pub fn new(n: usize) -> Sets {
        Sets((0..n as u32).collect())
    }

    pub fn find(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            self.0[i as usize] = self.0[self.0[i as usize] as usize];
            i = self.0[i as usize];
        }
        i
    }

    pub fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        let (low, high) = edge_key(a, b);
        self.0[high as usize] = low;
    }
}
