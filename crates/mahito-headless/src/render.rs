//! Pictures of the model, drawn without a graphics card or a window.

use std::collections::HashMap;

use mahito_kernel::{Bounds, EdgeCurve, V3, v3};

use crate::Camera;
use crate::export::{Part, bounds};
use crate::pack::{adler32, crc32, deflate};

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

struct Canvas {
    width: usize,
    height: usize,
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

pub(crate) fn png(scene: &Scene, view: &View) -> Vec<u8> {
    let (width, height) = (view.width.max(16), view.height.max(16));
    let camera = framed(&view.camera, scene, width as f64 / height as f64);
    let mut canvas = Canvas::new(width * FINE, height * FINE);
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
        scale: canvas.height as f64 / camera.extents.max(1e-9),
        half: [canvas.width as f64 * 0.5, canvas.height as f64 * 0.5],
        away: camera.perspective.then(|| camera.eye.dist(camera.target).max(1e-6)),
    };
    for (i, part) in scene.parts.iter().enumerate() {
        canvas.faces(&eye, part, TINTS[i % TINTS.len()]);
    }
    let line = (canvas.height as f32 / 900.0).clamp(1.0, 4.0);
    for part in &scene.parts {
        canvas.edges(&eye, part, line);
    }
    for sketch in &scene.sketches {
        canvas.line(&eye, sketch, line * 1.2, SKETCH);
    }
    canvas.axes(&eye);
    encode(width, height, &canvas.shrunk(width, height))
}

impl Canvas {
    fn new(width: usize, height: usize) -> Canvas {
        // Lighter at the top, one colour to a row, which also packs well.
        let row = |y: usize| {
            let t = y as f32 / height as f32;
            [0.97 - 0.10 * t, 0.98 - 0.09 * t, 0.99 - 0.07 * t]
        };
        let colour = (0..height).flat_map(|y| std::iter::repeat_n(row(y), width)).collect();
        Canvas { width, height, colour, depth: vec![f32::NEG_INFINITY; width * height] }
    }

    fn faces(&mut self, eye: &Eye, part: &Part, tint: [f32; 3]) {
        let solid = &part.brep.solid;
        let seen: Vec<[f32; 3]> = solid.points.iter().map(|p| eye.see(*p)).collect();
        let local = |n: V3| [n.dot(eye.right) as f32, n.dot(eye.up) as f32, n.dot(eye.back) as f32];
        for (t, facet) in solid.triangles() {
            let facet = &solid.facets[facet as usize];
            let face = &solid.faces[facet.face as usize];
            let [a, b, c] = t.map(|p| seen[p as usize]);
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
            self.triangle([a, b, c], normals, area, tint);
        }
    }

    fn triangle(&mut self, [a, b, c]: [[f32; 3]; 3], normals: [[f32; 3]; 3], area: f32, tint: [f32; 3]) {
        let low = |k: usize| a[k].min(b[k]).min(c[k]).floor().max(0.0) as usize;
        let high = |k: usize, most: usize| (a[k].max(b[k]).max(c[k]).ceil().max(0.0) as usize).min(most);
        let flat = normals[0] == normals[1] && normals[1] == normals[2];
        let even = shade(normals[0], tint);
        for y in low(1)..high(1, self.height) {
            for x in low(0)..high(0, self.width) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let side =
                    |p: [f32; 3], q: [f32; 3]| ((q[0] - p[0]) * (py - p[1]) - (q[1] - p[1]) * (px - p[0])) / area;
                let (u, v, w) = (side(b, c), side(c, a), side(a, b));
                if u < 0.0 || v < 0.0 || w < 0.0 {
                    continue;
                }
                let z = u * a[2] + v * b[2] + w * c[2];
                let i = y * self.width + x;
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

    fn edges(&mut self, eye: &Eye, part: &Part, width: f32) {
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
            self.line(eye, &points, width, INK);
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
                            self.line(eye, &[solid.points[a as usize], solid.points[b as usize]], width * 0.7, INK);
                        }
                        Some(_) => {}
                        None => drop(first.insert((a.min(b), a.max(b)), (facet.face, faces))),
                    }
                }
            }
        }
    }

    /// Draws a line where nothing is in front of it.
    fn line(&mut self, eye: &Eye, points: &[V3], width: f32, colour: [f32; 3]) {
        let seen: Vec<[f32; 3]> = points.iter().map(|p| eye.see(*p)).collect();
        for w in seen.windows(2) {
            let (a, b) = (w[0], w[1]);
            let steps = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()) * 1.5).ceil().clamp(1.0, 20_000.0) as usize;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let [x, y, z] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
                // The faces that meet in the edge are as near as it is, and may seem nearer.
                if self.open(x, y, z + 3.0) {
                    self.dot(x, y, width, colour);
                }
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
                    && (y as usize) < self.height
                    && self.depth[y as usize * self.width + x as usize] <= z
            })
        })
    }

    fn dot(&mut self, x: f32, y: f32, radius: f32, colour: [f32; 3]) {
        let r = radius.ceil() as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let (px, py) = (x.floor() as i32 + dx, y.floor() as i32 + dy);
                let far = (px as f32 + 0.5 - x).hypot(py as f32 + 0.5 - y);
                if far <= radius && px >= 0 && py >= 0 && (px as usize) < self.width && (py as usize) < self.height {
                    self.colour[py as usize * self.width + px as usize] = colour;
                }
            }
        }
    }

    /// The directions of x (red), y (green) and z (blue), in the corner.
    fn axes(&mut self, eye: &Eye) {
        let reach = self.height as f32 * 0.055;
        let at = [reach * 1.6, self.height as f32 - reach * 1.6];
        let mut arms = [(V3::X, [0.83, 0.18, 0.16]), (V3::Y, [0.16, 0.58, 0.22]), (V3::Z, [0.15, 0.34, 0.85])];
        arms.sort_by(|a, b| a.0.dot(eye.back).total_cmp(&b.0.dot(eye.back)));
        for (d, colour) in arms {
            let to = [d.dot(eye.right) as f32 * reach, -d.dot(eye.up) as f32 * reach];
            let steps = reach as usize * 2;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                self.dot(at[0] + to[0] * t, at[1] + to[1] * t, self.height as f32 / 480.0, colour);
            }
            self.dot(at[0] + to[0], at[1] + to[1], self.height as f32 / 220.0, colour);
        }
    }

    fn shrunk(&self, width: usize, height: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0.0f32; 3];
                for dy in 0..FINE {
                    for dx in 0..FINE {
                        let c = self.colour[(y * FINE + dy) * self.width + x * FINE + dx];
                        (0..3).for_each(|k| sum[k] += c[k]);
                    }
                }
                out.extend(sum.map(|v| (v * 255.0 / (FINE * FINE) as f32).round().clamp(0.0, 255.0) as u8));
            }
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

fn encode(width: usize, height: usize, rgb: &[u8]) -> Vec<u8> {
    let row = width * 3;
    let mut rows = Vec::with_capacity((row + 1) * height);
    for y in 0..height {
        let line = &rgb[y * row..(y + 1) * row];
        // Each row as its difference from the pixel to the left, or from the row above.
        let left = (0..row).map(|i| line[i].wrapping_sub(if i < 3 { 0 } else { line[i - 3] }));
        let above = |i: usize| if y == 0 { 0 } else { rgb[(y - 1) * row + i] };
        let up = (0..row).map(|i| line[i].wrapping_sub(above(i)));
        let cost = |it: &mut dyn Iterator<Item = u8>| it.map(|b| u64::from((b as i8).unsigned_abs())).sum::<u64>();
        if cost(&mut left.clone()) < cost(&mut up.clone()) {
            rows.push(1);
            rows.extend(left);
        } else {
            rows.push(2);
            rows.extend(up);
        }
    }
    let mut packed = vec![0x78, 0x9C];
    packed.extend(deflate(&rows));
    packed.extend(adler32(&rows).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let body: Vec<u8> = name.iter().chain(data).copied().collect();
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
    };
    let size = [(width as u32).to_be_bytes(), (height as u32).to_be_bytes()].concat();
    chunk(b"IHDR", &[&size[..], &[8, 2, 0, 0, 0]].concat());
    chunk(b"IDAT", &packed);
    chunk(b"IEND", &[]);
    out
}
