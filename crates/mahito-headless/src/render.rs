//! Pictures of the model, drawn without a graphics card or a window.

use std::collections::HashMap;
use std::ops::Range;

use mahito_kernel::{Bounds, EdgeCurve, V3, v3};
use mahito_model::units::Units;

use crate::Camera;
use crate::design::orientation;
use crate::export::{Part, bounds};
use crate::pack::{Deflate, adler32, crc32};

/// What is drawn: bodies, and the sketches nothing has been made of yet.
pub(crate) struct Scene {
    pub parts: Vec<Part>,
    pub sketches: Vec<Vec<V3>>,
    /// What was added and what was removed. The rest is faint then.
    pub change: Option<Change>,
}

#[derive(Clone, Default)]
pub(crate) struct Change {
    pub added: Vec<Part>,
    pub removed: Vec<Part>,
}

pub(crate) struct View {
    pub camera: Camera,
    /// Front, top, right and iso in one picture, whichever way the camera looks.
    pub all: bool,
    pub width: usize,
    pub height: usize,
    /// What the scale is told in.
    pub units: Units,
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
const PAPER: [f32; 3] = [0.95, 0.96, 0.97];
const RULE: [f32; 3] = [0.70, 0.73, 0.77];
/// Blue and orange, which also those can tell apart who cannot tell red from green.
const ADDED: [f32; 3] = [0.16, 0.52, 0.95];
const REMOVED: [f32; 3] = [1.00, 0.58, 0.10];
/// What did not change, seen with what did.
const PLAIN: [f32; 3] = [0.74, 0.74, 0.74];

/// What a picture is made of, in the order it is painted, in samples from the top left corner.
enum Shape {
    Face {
        corners: [[f32; 3]; 3],
        normals: [[f32; 3]; 3],
        area: f32,
        tint: [f32; 3],
        /// Kept apart, for a `Wash` to lay over the rest.
        over: bool,
    },
    /// Makes all there is so far faint, and lays over it what was kept apart. What is behind the rest
    /// shines through. For the lines that follow, only what was kept apart is in front of anything.
    Wash {
        from: [f32; 2],
        to: [f32; 2],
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
    Box {
        from: [f32; 2],
        to: [f32; 2],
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
            Shape::Box { from, to, .. } | Shape::Wash { from, to } => (from[1], to[1]),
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
    /// What is kept apart: its colour and depth. Empty until there is some.
    over: Vec<([f32; 3], f32)>,
}

/// Where a view goes in the picture, in samples.
#[derive(Clone, Copy)]
struct Pane {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    /// What is kept free of the model, above it and below.
    head: f64,
    foot: f64,
}

/// From model space to the canvas.
struct Eye {
    centre: V3,
    right: V3,
    up: V3,
    back: V3,
    scale: f64,
    /// Where the centre is on the canvas.
    middle: [f64; 2],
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
            (self.middle[0] + x * k * self.scale) as f32,
            (self.middle[1] - y * k * self.scale) as f32,
            (z * self.scale) as f32,
        ]
    }
}

impl Eye {
    /// The camera, moved back and centred to show everything if it is to fit.
    fn new(camera: &Camera, all: &Bounds, pane: &Pane) -> Eye {
        let back = (camera.eye - camera.target).unit();
        let mut right = camera.up.cross(back);
        if right.len() < 1e-9 {
            right = back.any_perpendicular();
        }
        let right = right.unit();
        let mut eye = Eye {
            centre: camera.target,
            right,
            up: back.cross(right),
            back,
            scale: pane.height / camera.extents.max(1e-9),
            middle: [pane.left + pane.width * 0.5, pane.top + pane.height * 0.5],
            away: camera.perspective.then(|| camera.eye.dist(camera.target).max(1e-6)),
        };
        let size = all.size();
        if !camera.fit || size == 0.0 {
            return eye;
        }
        eye.centre = all.centre();
        eye.away = eye.away.map(|_| size * 2.0);
        let (mut wide, mut high) = (size * 0.01, size * 0.01);
        for i in 0..8 {
            let pick = |bit: u32, a: f64, b: f64| if i & (1 << bit) == 0 { a } else { b };
            let (a, b) = (all.min, all.max);
            let p = v3(pick(0, a.x, b.x), pick(1, a.y, b.y), pick(2, a.z, b.z)) - eye.centre;
            wide = wide.max(p.dot(eye.right).abs());
            high = high.max(p.dot(eye.up).abs());
        }
        let free = pane.height - pane.head - pane.foot;
        eye.scale = (pane.width / wide).min(free / high) / 2.2;
        eye.middle[1] = pane.top + pane.head + free * 0.5;
        eye
    }

    /// How long a length along x, y or z is drawn, if that is the same for each of them that shows.
    /// In perspective it depends on where it is, and seen at some angle on which way it runs.
    fn measure(&self) -> Option<f64> {
        let drawn = [V3::X, V3::Y, V3::Z].map(|d| d.dot(self.right).hypot(d.dot(self.up)));
        let longest = drawn.into_iter().fold(0.0, f64::max);
        let even = drawn.iter().all(|k| *k < 1e-6 || (longest - k).abs() < 1e-6);
        (even && self.away.is_none()).then_some(longest)
    }
}

pub(crate) fn png(scene: &Scene, view: &View, strip: usize) -> Vec<u8> {
    let view = View { width: view.width.max(16), height: view.height.max(16), ..*view };
    painted(&composed(scene, &view), view.width, view.height, strip)
}

/// Everything there is to paint: the model from one side or from four, and what is written beside it.
fn composed(scene: &Scene, view: &View) -> Vec<Shape> {
    let (width, height) = (view.width, view.height);
    let sketched = Bounds::of(scene.sketches.iter().flatten().copied());
    let mut all = bounds(&scene.parts).join(&sketched);
    if let Some(change) = &scene.change {
        all = all.join(&bounds(&change.added)).join(&bounds(&change.removed));
    }
    // The side of a letter's dots, and the room a line of letters takes.
    let dot = ((width.min(height) as f64 / 480.0).round().max(1.0) * FINE as f64) as f32;
    let line = f64::from(dot) * 15.0;
    let columns = if view.all { 2 } else { 1 };
    let size = [width / columns * FINE, height / columns * FINE].map(|n| n as f64);
    // A small picture is better used for the model.
    let lettered = size[0] >= line * 12.0 && size[1] >= line * 8.0;
    let pane = |column: usize, row: usize| Pane {
        left: size[0] * column as f64,
        top: size[1] * row as f64,
        width: size[0],
        height: size[1],
        head: if lettered && (view.all || scene.change.is_some()) { line } else { 0.0 },
        foot: if lettered { line } else { 0.0 },
    };
    let mut shapes = Vec::new();
    if view.all {
        // As on a drawing: the top view above the front view, and the right one beside it.
        let sides = [("front", 3, 0, 1), ("top", 10, 0, 0), ("right", 9, 1, 1), ("iso", 7, 1, 0)];
        let mut views = sides.map(|(name, side, column, row)| {
            let (way, up) = orientation(side).unwrap_or((-V3::Z, V3::Y));
            let camera = Camera { eye: view.camera.target - way, up, fit: true, perspective: false, ..view.camera };
            let mut pane = pane(column, row);
            pane.foot = pane.foot.max(f64::from(reach(&pane)) * 2.7); // there is less room beside the axes here
            (name, Eye::new(&camera, &all, &pane), pane)
        });
        // One scale for the three flat ones puts what is in one of them right across from itself in the next.
        let scale = views[..3].iter().map(|(_, eye, _)| eye.scale).fold(f64::INFINITY, f64::min);
        views[..3].iter_mut().for_each(|(_, eye, _)| eye.scale = scale);
        for (name, eye, pane) in &views {
            draw(&mut shapes, scene, eye, pane);
            if lettered {
                scale_bar(&mut shapes, eye, pane, view.units, dot);
                letters(&mut shapes, name, [pane.left as f32 + dot * 6.0, pane.top as f32 + dot * 5.0], dot);
            }
        }
        let ([x, y], rule) = (size.map(|n| n as f32), FINE as f32);
        shapes.push(Shape::Box { from: [x, 0.0], to: [x + rule, y * 2.0], colour: RULE });
        shapes.push(Shape::Box { from: [0.0, y], to: [x * 2.0, y + rule], colour: RULE });
    } else {
        let mut pane = pane(0, 0);
        if view.camera.perspective || !view.camera.fit {
            pane.foot = 0.0;
        }
        let eye = Eye::new(&view.camera, &all, &pane);
        draw(&mut shapes, scene, &eye, &pane);
        if lettered {
            scale_bar(&mut shapes, &eye, &pane, view.units, dot);
        }
    }
    if lettered && scene.change.is_some() {
        legend(&mut shapes, (width * FINE) as f32, dot);
    }
    shapes
}

/// Which colour is what, in the top right corner.
fn legend(shapes: &mut Vec<Shape>, right: f32, dot: f32) {
    let mut left = right - dot * 6.0;
    for (word, colour) in [("removed", REMOVED), ("added", ADDED)] {
        left -= dot * 6.0 * word.len() as f32;
        letters(shapes, word, [left, dot * 5.0], dot);
        left -= dot * 11.0;
        shapes.push(Shape::Box { from: [left, dot * 5.0], to: [left + dot * 7.0, dot * 12.0], colour });
        left -= dot * 9.0;
    }
}

/// The model as one eye sees it, and the axes.
fn draw(shapes: &mut Vec<Shape>, scene: &Scene, eye: &Eye, pane: &Pane) {
    for (i, part) in scene.parts.iter().enumerate() {
        let tint = if scene.change.is_some() { PLAIN } else { TINTS[i % TINTS.len()] };
        faces(shapes, eye, part, tint, false);
    }
    let line = (pane.height as f32 / 900.0).clamp(1.0, 4.0);
    for part in &scene.parts {
        edges(shapes, eye, part, line, INK);
    }
    for sketch in &scene.sketches {
        lines(shapes, eye, sketch, line * 1.2, SKETCH);
    }
    if let Some(Change { added, removed }) = &scene.change {
        let changed = || added.iter().map(|part| (part, ADDED)).chain(removed.iter().map(|part| (part, REMOVED)));
        changed().for_each(|(part, tint)| faces(shapes, eye, part, tint, true));
        let [left, top] = [pane.left as f32, pane.top as f32];
        shapes.push(Shape::Wash { from: [left, top], to: [left + pane.width as f32, top + pane.height as f32] });
        changed().for_each(|(part, tint)| edges(shapes, eye, part, line, tint.map(|c| c * 0.5)));
    }
    axes(shapes, eye, pane);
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
    let mut canvas =
        Canvas { width: wide, height: high, rows: 0..0, colour: Vec::new(), depth: Vec::new(), over: Vec::new() };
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

fn faces(shapes: &mut Vec<Shape>, eye: &Eye, part: &Part, tint: [f32; 3], over: bool) {
    let solid = &part.brep.solid;
    let seen: Vec<[f32; 3]> = solid.points.iter().map(|p| eye.see(*p)).collect();
    let local = |n: V3| [n.dot(eye.right) as f32, n.dot(eye.up) as f32, n.dot(eye.back) as f32];
    // A surface shows its back as well.
    let back = solid.open.is_some();
    for (t, facet) in solid.triangles() {
        let facet = &solid.facets[facet as usize];
        let face = &solid.faces[facet.face as usize];
        let corners = t.map(|p| seen[p as usize]);
        let [a, b, c] = corners;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        // The canvas counts downwards, so what faces the eye turns the other way there.
        if area >= -1e-9 && !(back && area > 1e-9) {
            continue;
        }
        let side = if area > 0.0 { -1.0 } else { 1.0 };
        // Lit by the true surface, so that a round face looks round.
        let normals = t.map(|p| {
            let n = face.normal(solid.points[p as usize]);
            local(if n.dot(facet.flat.n) > 0.5 { n } else { facet.flat.n } * side)
        });
        shapes.push(Shape::Face { corners, normals, area, tint, over });
    }
}

fn edges(shapes: &mut Vec<Shape>, eye: &Eye, part: &Part, width: f32, colour: [f32; 3]) {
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
        lines(shapes, eye, &points, width, colour);
    }
    // Where a round face turns away from the eye.
    let solid = &brep.solid;
    let to_eye = |p: V3| match eye.away {
        Some(away) => eye.centre + eye.back * away - p,
        None => eye.back,
    };
    let mut first: HashMap<(u32, u32), (u32, bool)> = HashMap::new();
    let round = |face: u32| {
        let surface = &solid.faces[face as usize].surface;
        !surface.is_plane() && surface.free().is_none()
    };
    for facet in solid.facets.iter().filter(|f| round(f.face)) {
        let Some(p) = facet.loops.first().and_then(|l| l.first()) else { continue };
        let faces = facet.flat.n.dot(to_eye(solid.points[*p as usize])) > 0.0;
        for ring in &facet.loops {
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                match first.remove(&(a.min(b), a.max(b))) {
                    Some((face, other)) if face == facet.face && other != faces => {
                        lines(shapes, eye, &[solid.points[a as usize], solid.points[b as usize]], width * 0.7, colour);
                    }
                    Some(_) => {}
                    None => drop(first.insert((a.min(b), a.max(b)), (facet.face, faces))),
                }
            }
        }
    }
    // The facets of a twisted face can turn to and fro in a whole row, so there the line runs across
    // them, where the surface itself turns.
    let mut turned: HashMap<(u32, u32), f64> = HashMap::new();
    for (t, facet) in solid.triangles() {
        let source = solid.facets[facet as usize].face;
        let face = &solid.faces[source as usize];
        if face.surface.free().is_none() {
            continue;
        }
        let corners = t.map(|p| {
            let at = solid.points[p as usize];
            (at, *turned.entry((source, p)).or_insert_with(|| face.normal(at).dot(to_eye(at))))
        });
        let mut ends = Vec::new();
        for k in 0..3 {
            let ((a, s), (b, e)) = (corners[k], corners[(k + 1) % 3]);
            if (s > 0.0) != (e > 0.0) {
                ends.push(a.lerp(b, s / (s - e)));
            }
        }
        lines(shapes, eye, &ends, width * 0.7, INK);
    }
}

fn lines(shapes: &mut Vec<Shape>, eye: &Eye, points: &[V3], width: f32, colour: [f32; 3]) {
    let seen: Vec<[f32; 3]> = points.iter().map(|p| eye.see(*p)).collect();
    shapes.extend(seen.windows(2).map(|w| Shape::Line { from: w[0], to: w[1], width, colour }));
}

/// How far the axes in the corner reach.
fn reach(pane: &Pane) -> f32 {
    pane.height.min(pane.width) as f32 * 0.055
}

/// The directions of x (red), y (green) and z (blue), in the corner.
fn axes(shapes: &mut Vec<Shape>, eye: &Eye, pane: &Pane) {
    let reach = reach(pane);
    let at = [pane.left as f32 + reach * 1.6, (pane.top + pane.height) as f32 - reach * 1.6];
    let mut arms = [(V3::X, [0.83, 0.18, 0.16]), (V3::Y, [0.16, 0.58, 0.22]), (V3::Z, [0.15, 0.34, 0.85])];
    arms.sort_by(|a, b| a.0.dot(eye.back).total_cmp(&b.0.dot(eye.back)));
    for (d, colour) in arms {
        let to = [d.dot(eye.right) as f32 * reach, -d.dot(eye.up) as f32 * reach];
        let steps = reach as usize * 2;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let at = [at[0] + to[0] * t, at[1] + to[1] * t];
            shapes.push(Shape::Dot { at, radius: reach / 26.4, colour });
        }
        shapes.push(Shape::Dot { at: [at[0] + to[0], at[1] + to[1]], radius: reach / 12.1, colour });
    }
}

/// A round length and what it is, in the bottom right corner.
fn scale_bar(shapes: &mut Vec<Shape>, eye: &Eye, pane: &Pane, units: Units, dot: f32) {
    let Some(measure) = eye.measure() else { return };
    // In a slanted view this is shorter than the same length lying flat before the eye.
    let along = if measure < 1.0 - 1e-6 { " along x, y, z" } else { "" };
    let one = units.scale() * measure * eye.scale;
    let room = pane.width as f32 - reach(pane) * 3.0 - dot * 16.0;
    let lengths = (-6..=9).rev().flat_map(|power| [5.0, 2.0, 1.0].map(|n| (n * 10f64.powi(power), power)));
    let found = lengths.into_iter().find_map(|(length, power)| {
        let text = format!("{length:.*} {}{along}", (-power).max(0) as usize, units.symbol());
        let (long, wide) = ((length * one) as f32, text.len() as f32 * dot * 6.0);
        (long <= pane.width as f32 * 0.25 && long + wide <= room).then_some((text, long, wide))
    });
    let Some((text, long, wide)) = found.filter(|(_, long, _)| *long >= dot * 8.0) else { return };
    // To whole pixels, or it would blur.
    let whole = |x: f32| (x / FINE as f32).round() * FINE as f32;
    let (right, base) = ((pane.left + pane.width) as f32 - dot * 6.0, (pane.top + pane.height) as f32 - dot * 4.0);
    let (left, top) = (whole(right - long), base - dot * 7.0);
    let mut fill = |from, to, colour| shapes.push(Shape::Box { from, to, colour });
    if pane.foot == 0.0 {
        let edge = dot * 3.0; // the model may be behind it
        fill([left - wide - dot * 4.0 - edge, top - edge], [right + edge, base + edge], PAPER);
    }
    fill([left, base - dot * 4.0], [right, base - dot * 3.0], INK);
    fill([left, top + dot], [left + dot, base - dot], INK);
    fill([right - dot, top + dot], [right, base - dot], INK);
    letters(shapes, &text, [left - wide - dot * 4.0, top], dot);
}

/// The letters a picture needs, five dots wide and seven high.
const LETTERS: [(char, [u8; 7]); 32] = [
    ('0', [14, 17, 17, 17, 17, 17, 14]),
    ('1', [4, 12, 4, 4, 4, 4, 14]),
    ('2', [14, 17, 1, 2, 4, 8, 31]),
    ('3', [31, 2, 4, 2, 1, 17, 14]),
    ('4', [2, 6, 10, 18, 31, 2, 2]),
    ('5', [31, 16, 30, 1, 1, 17, 14]),
    ('6', [6, 8, 16, 30, 17, 17, 14]),
    ('7', [31, 1, 2, 4, 8, 8, 8]),
    ('8', [14, 17, 17, 14, 17, 17, 14]),
    ('9', [14, 17, 17, 15, 1, 2, 12]),
    ('.', [0, 0, 0, 0, 0, 12, 12]),
    (',', [0, 0, 0, 0, 12, 4, 8]),
    ('a', [0, 0, 14, 1, 15, 17, 15]),
    ('c', [0, 0, 14, 16, 16, 17, 14]),
    ('d', [1, 1, 13, 19, 17, 17, 15]),
    ('e', [0, 0, 14, 17, 31, 16, 14]),
    ('f', [6, 9, 8, 28, 8, 8, 8]),
    ('g', [0, 0, 15, 17, 15, 1, 14]),
    ('h', [16, 16, 22, 25, 17, 17, 17]),
    ('i', [4, 0, 12, 4, 4, 4, 14]),
    ('l', [12, 4, 4, 4, 4, 4, 14]),
    ('m', [0, 0, 26, 21, 21, 17, 17]),
    ('n', [0, 0, 22, 25, 17, 17, 17]),
    ('o', [0, 0, 14, 17, 17, 17, 14]),
    ('p', [0, 0, 30, 17, 30, 16, 16]),
    ('r', [0, 0, 22, 25, 16, 16, 16]),
    ('s', [0, 0, 14, 16, 14, 1, 30]),
    ('t', [8, 8, 28, 8, 8, 9, 6]),
    ('v', [0, 0, 17, 17, 17, 10, 4]),
    ('x', [0, 0, 17, 10, 4, 10, 17]),
    ('y', [0, 0, 17, 17, 15, 1, 14]),
    ('z', [0, 0, 31, 2, 4, 8, 31]),
];

/// Text from its top left corner, with dots of the size given.
fn letters(shapes: &mut Vec<Shape>, text: &str, at: [f32; 2], dot: f32) {
    for (i, letter) in text.chars().enumerate() {
        let Some((_, rows)) = LETTERS.iter().find(|(known, _)| *known == letter) else { continue };
        for (y, row) in rows.iter().enumerate() {
            for x in (0..5).filter(|x| row & (16 >> x) != 0) {
                let from = [at[0] + dot * (i * 6 + x) as f32, at[1] + dot * y as f32];
                shapes.push(Shape::Box { from, to: from.map(|v| v + dot), colour: INK });
            }
        }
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
        self.over.clear();
        self.rows = rows;
    }

    fn paint(&mut self, shape: &Shape) {
        match *shape {
            Shape::Face { corners, normals, area, tint, over } => self.triangle(corners, normals, area, tint, over),
            Shape::Wash { from, to } => {
                for y in (from[1] as usize).max(self.rows.start)..(to[1] as usize).min(self.rows.end) {
                    let start = (y - self.rows.start) * self.width;
                    (start + from[0] as usize..start + (to[0] as usize).min(self.width)).for_each(|i| self.wash(i));
                }
            }
            Shape::Line { from, to, width, colour } => self.line(from, to, width, colour),
            Shape::Dot { at, radius, colour } => self.dot(at[0], at[1], radius, colour),
            Shape::Box { from, to, colour } => {
                for y in (from[1] as usize).max(self.rows.start)..(to[1] as usize).min(self.rows.end) {
                    let start = (y - self.rows.start) * self.width;
                    let (left, right) = ((from[0] as usize).min(self.width), (to[0] as usize).min(self.width));
                    self.colour[start + left..start + right.max(left)].fill(colour);
                }
            }
        }
    }

    fn wash(&mut self, i: usize) {
        let mix = |a: [f32; 3], b: [f32; 3], part: f32| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * part);
        let (colour, z) = self.over.get(i).copied().unwrap_or((PAPER, f32::NEG_INFINITY));
        // Where the two share a face, neither is behind the other.
        let part = match z {
            f32::NEG_INFINITY => 0.0,
            z if z + 1.0 >= self.depth[i] => 0.92,
            _ => 0.55,
        };
        self.colour[i] = mix(mix(self.colour[i], PAPER, 0.6), colour, part);
        self.depth[i] = z;
    }

    fn triangle(&mut self, [a, b, c]: [[f32; 3]; 3], normals: [[f32; 3]; 3], area: f32, tint: [f32; 3], over: bool) {
        if over && self.over.is_empty() {
            self.over.resize(self.depth.len(), (PAPER, f32::NEG_INFINITY));
        }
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
                if z <= if over { self.over[i].1 } else { self.depth[i] } {
                    continue;
                }
                let colour = if flat {
                    even
                } else {
                    let n: [f32; 3] =
                        std::array::from_fn(|k| u * normals[0][k] + v * normals[1][k] + w * normals[2][k]);
                    shade(n, tint)
                };
                if over {
                    self.over[i] = (colour, z);
                } else {
                    (self.depth[i], self.colour[i]) = (z, colour);
                }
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
    use crate::Obj;
    use crate::tests::{open, run, twisted};

    /// From the front two sides of this body just turn away along its bottom, where their facets face
    /// to and fro.
    #[test]
    fn a_twisted_side_has_no_lines_across_it() {
        let part = Part { name: String::new(), brep: twisted(false).brep };
        let eye = Eye {
            centre: V3::ZERO,
            right: V3::X,
            up: V3::Z,
            back: -V3::Y,
            scale: 100.0,
            middle: [0.0, 0.0],
            away: None,
        };
        let mut shapes = Vec::new();
        edges(&mut shapes, &eye, &part, 1.0, INK);
        let across =
            |shape: &&Shape| matches!(shape, Shape::Line { from, to, .. } if (from[1] < -10.0) != (to[1] < -10.0));
        assert_eq!(shapes.iter().filter(across).count(), 4, "only the edges between the sides");
    }

    /// A line only goes through the steps that come near the rows there are, and must not miss one:
    /// just outside the picture there are some that still colour its first or last row.
    #[test]
    fn a_line_leaves_out_no_step_that_shows() {
        const HIGH: usize = 24;
        let canvas = || {
            let none = (Vec::new(), Vec::new(), Vec::new());
            let mut canvas =
                Canvas { width: 90, height: HIGH, rows: 0..0, colour: none.0, depth: none.1, over: none.2 };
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

    /// A block of 40 x 20 x 10 mm from one side, as shapes.
    fn block(side: usize, all: bool, perspective: bool) -> Vec<Shape> {
        let host = open();
        let script = "const s = root.sketches.add(root.xYConstructionPlane)
            s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(4, 2, 0))
            root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3)";
        run(&host, script);
        let mut state = host.state();
        let parts = state.parts(&Obj::Component("root".into())).expect("the block");
        let (way, up) = orientation(side).expect("a side");
        let camera = Camera { eye: -way, up, perspective, ..state.camera };
        composed(
            &Scene { parts, sketches: Vec::new(), change: None },
            &View { camera, all, width: 640, height: 480, units: Units::Millimetres },
        )
    }

    fn boxes(shapes: &[Shape]) -> Vec<[f32; 4]> {
        let each = shapes.iter().filter_map(|shape| match shape {
            Shape::Box { from, to, .. } => Some([from[0], from[1], to[0], to[1]]),
            _ => None,
        });
        each.collect()
    }

    /// The lines of the model, by how long they are drawn, and how far down and right they come.
    fn drawn(shapes: &[Shape]) -> Vec<(f32, [f32; 2])> {
        let each = shapes.iter().filter_map(|shape| match shape {
            Shape::Line { from, to, .. } => {
                Some(((to[0] - from[0]).hypot(to[1] - from[1]), [from[0].max(to[0]), from[1].max(to[1])]))
            }
            _ => None,
        });
        each.collect()
    }

    /// What is inside the part shines through it, and stays apart from what is at its surface.
    #[test]
    fn a_wash_shows_what_is_behind() {
        let none = (Vec::new(), Vec::new(), Vec::new());
        let mut canvas = Canvas { width: 40, height: 10, rows: 0..0, colour: none.0, depth: none.1, over: none.2 };
        canvas.clear(0..10);
        let face = |x: f32, z: f32, tint, over| Shape::Face {
            corners: [[x, 0.0, z], [x, 20.0, z], [x + 20.0, 0.0, z]],
            normals: [[0.0, 0.0, 1.0]; 3],
            area: -400.0,
            tint,
            over,
        };
        canvas.paint(&face(0.0, 5.0, PLAIN, false));
        canvas.paint(&face(20.0, 5.0, PLAIN, false));
        canvas.paint(&face(0.0, 5.0, REMOVED, true));
        canvas.paint(&face(20.0, -5.0, REMOVED, true));
        canvas.paint(&Shape::Wash { from: [0.0, 0.0], to: [40.0, 10.0] });
        let orange = |x: usize| canvas.colour[40 + x][0] - canvas.colour[40 + x][2];
        assert!(orange(2) > 0.6 && orange(22) > 0.3 && orange(22) < orange(2) * 0.8, "{} {}", orange(2), orange(22));
        assert_eq!(canvas.depth[40 + 22], -5.0, "its edges are not hidden by the part");
    }

    #[test]
    fn a_bar_is_as_long_as_it_says() {
        for side in [3, 10, 7] {
            let shapes = block(side, false, false);
            let bar = boxes(&shapes).into_iter().max_by(|a, b| (a[2] - a[0]).total_cmp(&(b[2] - b[0]))).unwrap();
            let longest = drawn(&shapes).iter().map(|(long, _)| *long).fold(0.0, f32::max);
            let told = (bar[2] - bar[0]) / longest * 40.0;
            assert!((told - 10.0).abs() < 0.1, "from side {side} it is {told} mm");
            let lowest = drawn(&shapes).iter().map(|(_, [_, y])| *y).fold(0.0, f32::max);
            assert!(boxes(&shapes).iter().all(|b| b[1] > lowest), "it is clear of the model");
        }
        assert!(boxes(&block(7, false, true)).is_empty(), "no length holds everywhere in perspective");
    }

    #[test]
    fn flat_views_line_up() {
        let shapes = block(7, true, false);
        // Of each view, the lowest and rightmost its lines come. The picture is 1280 x 960 samples.
        let [mut front, mut top, mut right] = [[0.0f32; 2]; 3];
        for (_, [x, y]) in drawn(&shapes) {
            let view = match (x < 640.0, y < 480.0) {
                (true, false) => &mut front,
                (true, true) => &mut top,
                (false, false) => &mut right,
                (false, true) => continue,
            };
            *view = [view[0].max(x), view[1].max(y)];
        }
        assert!((front[0] - top[0]).abs() < 0.01 && (front[1] - right[1]).abs() < 0.01, "{front:?} {top:?} {right:?}");
        let half = |edge: f32, middle: f32| edge - middle;
        assert!((half(front[0], 320.0) / half(right[0], 960.0) - 2.0).abs() < 0.01, "40 mm against 20 mm");
    }

    #[test]
    fn every_letter_is_there() {
        let units = [Units::Millimetres, Units::Centimetres, Units::Metres, Units::Inches, Units::Feet];
        let words = ["0123456789.", "front", "top", "right", "iso", "along x, y, z", "added", "removed"];
        for letter in words.into_iter().chain(units.map(Units::symbol)).flat_map(str::chars).filter(|c| *c != ' ') {
            assert!(LETTERS.iter().any(|(known, _)| *known == letter), "{letter}");
        }
    }
}
