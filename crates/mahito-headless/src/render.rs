//! Pictures of the model, drawn without a graphics card or a window.

use std::collections::HashMap;
use std::ops::Range;

use mahito_kernel::{Bounds, EdgeCurve, V3, v3};

use crate::Camera;
use crate::export::{Part, bounds};
use crate::pack::{Deflate, adler32, crc32};

/// What is drawn: bodies, and the sketches nothing has been made of yet.
pub(crate) struct Scene {
    pub parts: Vec<Part>,
    pub sketches: Vec<Vec<V3>>,
}

pub(crate) struct View {
    pub camera: Camera,
    pub width: usize,
    pub height: usize,
}

/// Samples along each side of a pixel.
const FINE: usize = 2;
/// Rows of samples drawn at a time, so that memory follows the width of a picture and not its height.
pub(crate) const STRIP: usize = 256;

const TINTS: [[f32; 3]; 8] = [
    [0.66, 0.72, 0.79],
    [0.86, 0.71, 0.52],
    [0.60, 0.77, 0.64],
    [0.82, 0.62, 0.62],
    [0.70, 0.65, 0.84],
    [0.56, 0.76, 0.80],
    [0.84, 0.80, 0.55],
    [0.74, 0.74, 0.74],
];
const INK: [f32; 3] = [0.13, 0.15, 0.19];
const SKETCH: [f32; 3] = [0.10, 0.42, 0.86];

/// What a picture is made of, in the order it is painted, in samples from the top left corner.
enum Shape {
    Face {
        corners: [[f32; 3]; 3],
        normals: [[f32; 3]; 3],
        area: f32,
        tint: [f32; 3],
    },
    /// Seen where nothing is in front of it.
    Line {
        from: [f32; 3],
        to: [f32; 3],
        width: f32,
        colour: [f32; 3],
    },
    Dot {
        at: [f32; 2],
        radius: f32,
        colour: [f32; 3],
    },
}

impl Shape {
    /// The highest and the lowest row it touches.
    fn rows(&self) -> (f32, f32) {
        match self {
            Shape::Face { corners: [a, b, c], .. } => (a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1])),
            Shape::Line { from, to, width, .. } => (from[1].min(to[1]) - width, from[1].max(to[1]) + width),
            Shape::Dot { at, radius, .. } => (at[1] - radius, at[1] + radius),
        }
    }
}

/// Some rows of the picture.
struct Canvas {
    width: usize,
    /// Of the whole picture.
    height: usize,
    /// The rows that are here.
    rows: Range<usize>,
    colour: Vec<[f32; 3]>,
    depth: Vec<f32>,
}

/// From model space to the canvas.
struct Eye {
    centre: V3,
    right: V3,
    up: V3,
    back: V3,
    scale: f64,
    half: [f64; 2],
    /// How far the eye is, for perspective.
    away: Option<f64>,
}

impl Eye {
    fn see(&self, p: V3) -> [f32; 3] {
        let d = p - self.centre;
        let (x, y, z) = (d.dot(self.right), d.dot(self.up), d.dot(self.back));
        let (k, z) = match self.away {
            // One over the distance stays straight across a triangle.
            Some(away) => (away / (away - z).max(away * 1e-3), away / (away - z).max(away * 1e-3) * away),
            None => (1.0, z),
        };
        [
            (self.half[0] + x * k * self.scale) as f32,
            (self.half[1] - y * k * self.scale) as f32,
            (z * self.scale) as f32,
        ]
    }
}

/// The camera, moved back and centred to show everything if it is to fit.
fn framed(camera: &Camera, scene: &Scene, aspect: f64) -> Camera {
    let lines = Bounds::of(scene.sketches.iter().flatten().copied());
    let b = bounds(&scene.parts).join(&lines);
    let size = b.size();
    if !camera.fit || size == 0.0 {
        return *camera;
    }
    let back = (camera.eye - camera.target).unit();
    let right = camera.up.cross(back).unit();
    let up = back.cross(right);
    let c = b.centre();
    let (mut wide, mut high) = (0.0_f64, 0.0_f64);
    for i in 0..8 {
        let pick = |bit: u32, a: f64, b: f64| if i & (1 << bit) == 0 { a } else { b };
        let p = v3(pick(0, b.min.x, b.max.x), pick(1, b.min.y, b.max.y), pick(2, b.min.z, b.max.z)) - c;
        wide = wide.max(p.dot(right).abs());
        high = high.max(p.dot(up).abs());
    }
    Camera { eye: c + back * size * 2.0, target: c, extents: high.max(wide / aspect).max(size * 0.01) * 2.2, ..*camera }
}

pub(crate) fn png(scene: &Scene, view: &View, strip: usize) -> Vec<u8> {
    let (width, height) = (view.width.max(16), view.height.max(16));
    let camera = framed(&view.camera, scene, width as f64 / height as f64);
    let (wide, high) = (width * FINE, height * FINE);
    let back = (camera.eye - camera.target).unit();
    let mut right = camera.up.cross(back);
    if right.len() < 1e-9 {
        right = back.any_perpendicular();
    }
    let right = right.unit();
    let eye = Eye {
        centre: camera.target,
        right,
        up: back.cross(right),
        back,
        scale: high as f64 / camera.extents.max(1e-9),
        half: [wide as f64 * 0.5, high as f64 * 0.5],
        away: camera.perspective.then(|| camera.eye.dist(camera.target).max(1e-6)),
    };
    let mut shapes = Vec::new();
    for (i, part) in scene.parts.iter().enumerate() {
        faces(&mut shapes, &eye, part, TINTS[i % TINTS.len()]);
    }
    let line = (high as f32 / 900.0).clamp(1.0, 4.0);
    for part in &scene.parts {
        edges(&mut shapes, &eye, part, line);
    }
    for sketch in &scene.sketches {
        lines(&mut shapes, &eye, sketch, line * 1.2, SKETCH);
    }
    axes(&mut shapes, &eye, high as f32);
    painted(&shapes, width, height, strip)
}

/// The shapes as a picture, painted a strip of rows at a time.
fn painted(shapes: &[Shape], width: usize, height: usize, strip: usize) -> Vec<u8> {
    let (wide, high) = (width * FINE, height * FINE);
    // A line looks for what is in front of it one row past its own width.
    let beyond = shapes.iter().map(|shape| if let Shape::Line { width, .. } = shape { *width } else { 0.0 });
    let beyond = beyond.fold(0.0, f32::max).ceil() as usize + 1;
    let mut strips: Vec<Vec<u32>> = vec![Vec::new(); high.div_ceil(strip)];
    for (i, shape) in shapes.iter().enumerate() {
        let (first, last) = shape.rows();
        if last < 0.0 || first >= high as f32 {
            continue;
        }
        let within = |row: usize| (row / strip).min(strips.len() - 1);
        let (first, last) = (within((first as usize).saturating_sub(beyond)), within(last as usize + beyond));
        strips[first..=last].iter_mut().for_each(|on| on.push(i as u32));
    }
    let mut out = Png::new(width, height);
    let mut canvas = Canvas { width: wide, height: high, rows: 0..0, colour: Vec::new(), depth: Vec::new() };
    for (i, on) in strips.iter().enumerate() {
        let rows = i * strip..((i + 1) * strip).min(high);
        canvas.clear(rows.start.saturating_sub(beyond)..(rows.end + beyond).min(high));
        for shape in on {
            canvas.paint(&shapes[*shape as usize]);
        }
        for y in rows.step_by(FINE) {
            out.row(&canvas.shrunk(y));
        }
    }
    out.finish()
}

fn faces(shapes: &mut Vec<Shape>, eye: &Eye, part: &Part, tint: [f32; 3]) {
    let solid = &part.brep.solid;
    let seen: Vec<[f32; 3]> = solid.points.iter().map(|p| eye.see(*p)).collect();
    let local = |n: V3| [n.dot(eye.right) as f32, n.dot(eye.up) as f32, n.dot(eye.back) as f32];
    for (t, facet) in solid.triangles() {
        let facet = &solid.facets[facet as usize];
        let face = &solid.faces[facet.face as usize];
        let corners = t.map(|p| seen[p as usize]);
        let [a, b, c] = corners;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        // The canvas counts downwards, so what faces the eye turns the other way there.
        if area >= -1e-9 {
            continue;
        }
        // Lit by the true surface, so that a round face looks round.
        let normals = t.map(|p| {
            let n = face.normal(solid.points[p as usize]);
            local(if n.dot(facet.flat.n) > 0.5 { n } else { facet.flat.n })
        });
        shapes.push(Shape::Face { corners, normals, area, tint });
    }
}

fn edges(shapes: &mut Vec<Shape>, eye: &Eye, part: &Part, width: f32) {
    let brep = &*part.brep;
    for edge in &brep.edges {
        let points: Vec<V3> = match &edge.curve {
            EdgeCurve::Circle { frame, r, start, sweep } => {
                let n = ((sweep.abs() / 0.035).ceil() as usize).max(2);
                let at = |i: usize| start + sweep * i as f64 / n as f64;
                (0..=n).map(|i| frame.point(v3(r * at(i).cos(), r * at(i).sin(), 0.0))).collect()
            }
            _ => edge.points.clone(),
        };
        lines(shapes, eye, &points, width, INK);
    }
    // Where a round face turns away from the eye.
    let solid = &brep.solid;
    let mut first: HashMap<(u32, u32), (u32, bool)> = HashMap::new();
    for facet in solid.facets.iter().filter(|f| !solid.faces[f.face as usize].surface.is_plane()) {
        let Some(p) = facet.loops.first().and_then(|l| l.first()) else { continue };
        let to_eye = match eye.away {
            Some(away) => eye.centre + eye.back * away - solid.points[*p as usize],
            None => eye.back,
        };
        let faces = facet.flat.n.dot(to_eye) > 0.0;
        for ring in &facet.loops {
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                match first.remove(&(a.min(b), a.max(b))) {
                    Some((face, other)) if face == facet.face && other != faces => {
                        lines(shapes, eye, &[solid.points[a as usize], solid.points[b as usize]], width * 0.7, INK);
                    }
                    Some(_) => {}
                    None => drop(first.insert((a.min(b), a.max(b)), (facet.face, faces))),
                }
            }
        }
    }
}

fn lines(shapes: &mut Vec<Shape>, eye: &Eye, points: &[V3], width: f32, colour: [f32; 3]) {
    let seen: Vec<[f32; 3]> = points.iter().map(|p| eye.see(*p)).collect();
    shapes.extend(seen.windows(2).map(|w| Shape::Line { from: w[0], to: w[1], width, colour }));
}

/// The directions of x (red), y (green) and z (blue), in the corner.
fn axes(shapes: &mut Vec<Shape>, eye: &Eye, height: f32) {
    let reach = height * 0.055;
    let at = [reach * 1.6, height - reach * 1.6];
    let mut arms = [(V3::X, [0.83, 0.18, 0.16]), (V3::Y, [0.16, 0.58, 0.22]), (V3::Z, [0.15, 0.34, 0.85])];
    arms.sort_by(|a, b| a.0.dot(eye.back).total_cmp(&b.0.dot(eye.back)));
    for (d, colour) in arms {
        let to = [d.dot(eye.right) as f32 * reach, -d.dot(eye.up) as f32 * reach];
        let steps = reach as usize * 2;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let at = [at[0] + to[0] * t, at[1] + to[1] * t];
            shapes.push(Shape::Dot { at, radius: height / 480.0, colour });
        }
        shapes.push(Shape::Dot { at: [at[0] + to[0], at[1] + to[1]], radius: height / 220.0, colour });
    }
}

impl Canvas {
    /// Goes on to other rows, with nothing on them yet.
    fn clear(&mut self, rows: Range<usize>) {
        // Lighter at the top, one colour to a row, which also packs well.
        let row = |y: usize| {
            let t = y as f32 / self.height as f32;
            [0.97 - 0.10 * t, 0.98 - 0.09 * t, 0.99 - 0.07 * t]
        };
        self.colour.clear();
        self.colour.extend(rows.clone().flat_map(|y| std::iter::repeat_n(row(y), self.width)));
        self.depth.clear();
        self.depth.resize(rows.len() * self.width, f32::NEG_INFINITY);
        self.rows = rows;
    }

    fn paint(&mut self, shape: &Shape) {
        match *shape {
            Shape::Face { corners, normals, area, tint } => self.triangle(corners, normals, area, tint),
            Shape::Line { from, to, width, colour } => self.line(from, to, width, colour),
            Shape::Dot { at, radius, colour } => self.dot(at[0], at[1], radius, colour),
        }
    }

    fn triangle(&mut self, [a, b, c]: [[f32; 3]; 3], normals: [[f32; 3]; 3], area: f32, tint: [f32; 3]) {
        let low = |k: usize| a[k].min(b[k]).min(c[k]).floor().max(0.0) as usize;
        let high = |k: usize, most: usize| (a[k].max(b[k]).max(c[k]).ceil().max(0.0) as usize).min(most);
        let flat = normals[0] == normals[1] && normals[1] == normals[2];
        let even = shade(normals[0], tint);
        for y in low(1).max(self.rows.start)..high(1, self.rows.end) {
            for x in low(0)..high(0, self.width) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let side =
                    |p: [f32; 3], q: [f32; 3]| ((q[0] - p[0]) * (py - p[1]) - (q[1] - p[1]) * (px - p[0])) / area;
                let (u, v, w) = (side(b, c), side(c, a), side(a, b));
                if u < 0.0 || v < 0.0 || w < 0.0 {
                    continue;
                }
                let z = u * a[2] + v * b[2] + w * c[2];
                let i = (y - self.rows.start) * self.width + x;
                if z <= self.depth[i] {
                    continue;
                }
                self.depth[i] = z;
                self.colour[i] = if flat {
                    even
                } else {
                    let n: [f32; 3] =
                        std::array::from_fn(|k| u * normals[0][k] + v * normals[1][k] + w * normals[2][k]);
                    shade(n, tint)
                };
            }
        }
    }

    fn line(&mut self, a: [f32; 3], b: [f32; 3], width: f32, colour: [f32; 3]) {
        let steps = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()) * 1.5).ceil().clamp(1.0, 20_000.0) as usize;
        // Only the steps that come near these rows: from just outside them a wide line still shows.
        let reach = |row: f32| (row - a[1]) / (b[1] - a[1]) * steps as f32;
        let (from, to) = (reach(self.rows.start as f32 - 2.0), reach(self.rows.end as f32 + 2.0));
        let (first, last) = if (b[1] - a[1]).abs() < 1.0 { (0.0, steps as f32) } else { (from.min(to), from.max(to)) };
        for i in (first - 1.0).max(0.0) as usize..=((last + 2.0).max(0.0) as usize).min(steps) {
            let t = i as f32 / steps as f32;
            let [x, y, z] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
            // The faces that meet in the edge are as near as it is, and may seem nearer.
            if self.open(x, y, z + 3.0) {
                self.dot(x, y, width, colour);
            }
        }
    }

    /// Whether something at this depth shows at a place, or right next to it.
    fn open(&self, x: f32, y: f32, z: f32) -> bool {
        (-1..=1).any(|dy: i32| {
            (-1..=1).any(|dx: i32| {
                let (x, y) = (x as i32 + dx, y as i32 + dy);
                x >= 0
                    && y >= 0
                    && (x as usize) < self.width
                    && self.rows.contains(&(y as usize))
                    && self.depth[(y as usize - self.rows.start) * self.width + x as usize] <= z
            })
        })
    }

    fn dot(&mut self, x: f32, y: f32, radius: f32, colour: [f32; 3]) {
        let r = radius.ceil() as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let (px, py) = (x.floor() as i32 + dx, y.floor() as i32 + dy);
                let far = (px as f32 + 0.5 - x).hypot(py as f32 + 0.5 - y);
                if far <= radius
                    && px >= 0
                    && py >= 0
                    && (px as usize) < self.width
                    && self.rows.contains(&(py as usize))
                {
                    self.colour[(py as usize - self.rows.start) * self.width + px as usize] = colour;
                }
            }
        }
    }

    /// The row of pixels that begins at this row of samples.
    fn shrunk(&self, y: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width / FINE * 3);
        for x in 0..self.width / FINE {
            let mut sum = [0.0f32; 3];
            for dy in 0..FINE {
                for dx in 0..FINE {
                    let c = self.colour[(y - self.rows.start + dy) * self.width + x * FINE + dx];
                    (0..3).for_each(|k| sum[k] += c[k]);
                }
            }
            out.extend(sum.map(|v| (v * 255.0 / (FINE * FINE) as f32).round().clamp(0.0, 255.0) as u8));
        }
        out
    }
}

/// A soft light from over the left shoulder, a weaker one from the right.
fn shade(n: [f32; 3], tint: [f32; 3]) -> [f32; 3] {
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
    let lit = |l: [f32; 3]| ((n[0] * l[0] + n[1] * l[1] + n[2] * l[2]) / length).max(0.0);
    let key = lit([-0.42, 0.62, 0.66]);
    let light = 0.40 + 0.52 * key + 0.28 * lit([0.75, 0.05, 0.66]);
    let shine = 0.10 * key.powi(24);
    tint.map(|c| (c * light + shine).min(1.0))
}

/// A PNG file that is given its pixels a row at a time.
struct Png {
    size: [usize; 2],
    above: Vec<u8>,
    packed: Deflate,
    sum: u32,
}

impl Png {
    fn new(width: usize, height: usize) -> Png {
        Png { size: [width, height], above: vec![0; width * 3], packed: Deflate::new(), sum: 1 }
    }

    fn row(&mut self, line: &[u8]) {
        // Each row as its difference from the pixel to the left, or from the row above.
        let left = (0..line.len()).map(|i| line[i].wrapping_sub(if i < 3 { 0 } else { line[i - 3] }));
        let up = line.iter().zip(&self.above).map(|(a, b)| a.wrapping_sub(*b));
        let cost = |it: &mut dyn Iterator<Item = u8>| it.map(|b| u64::from((b as i8).unsigned_abs())).sum::<u64>();
        let row: Vec<u8> = if cost(&mut left.clone()) < cost(&mut up.clone()) {
            std::iter::once(1).chain(left).collect()
        } else {
            std::iter::once(2).chain(up).collect()
        };
        self.packed.write(&row);
        self.sum = adler32(self.sum, &row);
        self.above.copy_from_slice(line);
    }

    fn finish(self) -> Vec<u8> {
        let mut packed = vec![0x78, 0x9C];
        packed.extend(self.packed.finish());
        packed.extend(self.sum.to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |name: &[u8; 4], data: &[u8]| {
            out.extend((data.len() as u32).to_be_bytes());
            let body: Vec<u8> = name.iter().chain(data).copied().collect();
            out.extend(&body);
            out.extend(crc32(&body).to_be_bytes());
        };
        let size = self.size.map(|n| (n as u32).to_be_bytes()).concat();
        chunk(b"IHDR", &[&size[..], &[8, 2, 0, 0, 0]].concat());
        chunk(b"IDAT", &packed);
        chunk(b"IEND", &[]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line only goes through the steps that come near the rows there are, and must not miss one:
    /// just outside the picture there are some that still colour its first or last row.
    #[test]
    fn a_line_leaves_out_no_step_that_shows() {
        const HIGH: usize = 24;
        let canvas = || {
            let mut canvas = Canvas { width: 90, height: HIGH, rows: 0..0, colour: Vec::new(), depth: Vec::new() };
            canvas.clear(0..HIGH);
            canvas
        };
        for tenth in 0..400 {
            let y = tenth as f32 * 0.1 - 8.0;
            for (rise, width) in [(0.4, 1.0), (1.7, 2.7), (-3.0, 4.8), (9.0, 0.7), (-40.0, 1.6), (900.0, 2.0)] {
                let (from, to) = ([-3.0, y, 0.0], [95.0, y + rise, 0.0]);
                let mut fast = canvas();
                fast.line(from, to, width, INK);
                let mut every = canvas();
                let steps = (f32::max(98.0, f32::abs(rise)) * 1.5).ceil() as usize;
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    let [x, y, z] = std::array::from_fn(|k| from[k] + (to[k] - from[k]) * t);
                    if every.open(x, y, z + 3.0) {
                        every.dot(x, y, width, INK);
                    }
                }
                assert!(fast.colour == every.colour, "from {y}, rising {rise}, {width} wide");
            }
        }
    }
}
