//! Parts made at random (`parity/random.rs`), and what is true of any part however it was made. A few
//! with every run of the tests, and as many as you like by hand:
//!
//! ```sh
//! SEEDS=1000..3000 cargo test -p mahito-headless --test random -- --nocapture
//! ```
//!
//! A part that comes out wrong is told with its seed and a script for `ma run`. One that was mended
//! is worth a parity case: its script does for that, with `return measure()` after it.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};
use std::panic::catch_unwind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use mahito_headless::Headless;
use mahito_kernel::surface::settle;
use mahito_kernel::{Bounds, Brep, Op, Solid, V3, combine};
use mahito_model::units::Units;
use mahito_model::{Document, Model, ModelError};
use mahito_script::{Host, Job, Options, execute};

#[path = "../../../parity/random.rs"]
mod random;
use random::{Dice, NOTHING_THERE, Op as How, Part, Shape, Step, refuses};

/// The parts that every run of the tests makes, and why these. The modeller refuses none of them. When
/// it does, what worked does not any more.
const FEW: &[(u64, &str)] = &[
    (92, "a join that touches face to face"),
    (722, "a join that only touches, in the base of two cuts"),
    (770, "a join that touches, after a ball was cut out"),
    (941, "a join that touches, far from the origin"),
    (401, "a cut that touches face to face"),
    (616, "a cut that touches, and is turned a little"),
    (131, "a cut that only touches, and so meets nothing"),
    (11, "coplanar faces, far from the origin"),
    (22, "coplanar faces, and cones that are nearly cylinders"),
    (51, "coplanar faces of three solids"),
    (275, "coplanar faces in a cut"),
    (362, "coplanar faces in an intersection"),
    (446, "coplanar faces, and a cone's tip"),
    (60, "a wall of 20 µm"),
    (171, "a wall of 13 µm"),
    (411, "a wall of 26 µm"),
    (12, "free-form edges, and a ring cut out"),
    (54, "an intersection, and a rod across it"),
    (114, "a cone cut out of a rod"),
    (735, "a join that leaves two facets on one another"),
    (437, "a cut 0.1 µm from a corner, 20 m from the origin"),
    (975, "a cone's tip that just touches a rod"),
    (87, "slivers that turn inside out in the mesh"),
    (46, "a sliver that makes the box too large"),
    (98, "two facets that cut off the same corner of the mesh"),
    (75, "a hollow inside, which no face outside leads to"),
];

/// What a check found wrong.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sign {
    /// The exported mesh is open or folded.
    Mesh,
    /// Material where there is none, or none where there is.
    Place,
    /// Volume or area depend on the facets.
    Volume,
    Area,
    /// The bounding box is too large, or too small.
    Box,
    /// Two cuts do not leave the same in either order.
    Order,
    Other,
}

/// The seeds up to 3200 whose parts come out wrong: why, how it shows, and which. They are told, but
/// fail only if it shows in another way. What no seed shows was found with parts made for it.
const KNOWN: &[(&str, &[Sign], &[u64])] = &[
    (
        "a flat face folds over itself in the mesh, or the mesh stays open there",
        &[Sign::Mesh],
        &[63, 517, 675, 843, 999, 1258, 1576, 1847, 1894, 2390, 2620, 2896],
    ),
    (
        "the bounding box is off where surfaces nearly touch, by up to 0.1 mm",
        &[Sign::Box],
        &[838, 1258, 1904, 2390, 2409, 2636],
    ),
    ("two cuts divide the same shape into other faces in the other order", &[Sign::Order], &[791]),
    ("the area along a free-form edge is off by up to 1 in 15 000", &[Sign::Area], &[682, 1336, 1904, 2277, 2896]),
    (
        "a wall or a step thinner than the height of a facet is not there, or in part: 5 µm between a ball and the \
         rod it is cut out of, a hole that breaks out by 5 µm, a ball that stands 4 µm out of a rod",
        &[Sign::Volume, Sign::Place, Sign::Box],
        &[],
    ),
];

/// How near two volumes in cm³ or areas in cm² have to be that are the same by reason. The parts are a
/// few centimetres in size. Exact faces give 12 digits, but an edge that is no line, circle or ellipse
/// is integrated between points. `ma push` calls 5e-4 the same: this is what may be lost of that.
const NEAR: f64 = 2e-5;

/// Two points in cm that are one to the modeller.
const SAME: f64 = 1e-6;

/// Facets round a full turn, as `build.rs` has them in a model and `export.rs` in the finest mesh.
const TURN: f64 = 72.0;
const FINE: usize = 180;

/// What came of a part.
#[derive(Default)]
struct Came {
    wrong: Vec<(Sign, String)>,
    /// Why the modeller refused it, or something that was to be made of it.
    refused: Vec<String>,
    /// A cut or an intersection had nothing to work on.
    missed: bool,
    /// The scripts of what went wrong or was refused.
    scripts: Vec<String>,
}

impl Came {
    fn wrong(&mut self, sign: Sign, what: impl Into<String>) {
        self.wrong.push((sign, what.into()));
    }

    fn differ(&mut self, sign: Sign, what: &str, a: f64, b: f64, near: f64) {
        let off = (a - b).abs();
        if off.is_nan() || off > near * a.abs().max(b.abs()).max(1.0) {
            self.wrong(sign, format!("{what}: {a} and {b}, {off:.1e} apart"));
        }
    }

    /// Refusing is right, and any other error is not.
    fn failed(&mut self, code: &str, why: &str) {
        if refuses(code, why) {
            self.refused.push(why.to_owned())
        } else {
            self.wrong(Sign::Other, format!("{code}: {why}"))
        }
    }

    /// What the kernel makes of two solids. None if it refuses.
    fn combined(&mut self, a: &Solid, b: &Solid, op: Op) -> Option<Solid> {
        let made = combine(a, b, op).map_err(ModelError::from);
        made.map_err(|e| self.failed(e.code, &format!("{op:?}: {e}"))).ok()
    }

    fn keep(&mut self, script: String, before: (usize, usize)) {
        if (self.wrong.len(), self.refused.len()) != before {
            self.scripts.push(script);
        }
    }

    fn count(&self) -> (usize, usize) {
        (self.wrong.len(), self.refused.len())
    }
}

impl Step {
    /// How far a point is outside of the shape, or below zero inside: never further than it says.
    /// From the numbers alone, without the modeller.
    fn outside(&self, p: [f64; 3]) -> f64 {
        let [x, y, z] = match self.plane {
            0 => p,
            1 => [p[0], -p[2], p[1]],
            _ => [-p[2], p[1], p[0]],
        };
        let (x, y, z) = (x - self.x, y - self.y, z - self.off);
        match self.shape {
            Shape::Box { a, b, turn, h } => {
                let (sin, cos) = turn.to_radians().sin_cos();
                let (u, v) = (x * cos + y * sin, y * cos - x * sin);
                (u.abs() - a).max(v.abs() - b).max(-z).max(z - h)
            }
            Shape::Rod { r, h } => (x.hypot(y) - r).max(-z).max(z - h),
            Shape::Ball { r } => x.hypot(y).hypot(z) - r,
            Shape::Ring { far, r } => (x.hypot(z) - far).hypot(y) - r,
            Shape::Cone { r, top, h } => {
                let slope = (r - top) / h;
                ((x.hypot(z) - r + slope * y) / 1f64.hypot(slope)).max(-y).max(y - h)
            }
        }
    }

    /// The box round it: two corners.
    fn within(&self) -> [[f64; 3]; 2] {
        let (low, high) = match self.shape {
            Shape::Box { a, b, turn, h } => {
                let (sin, cos) = turn.to_radians().sin_cos();
                let (u, v) = (a * cos.abs() + b * sin.abs(), a * sin.abs() + b * cos.abs());
                ([-u, -v, 0.0], [u, v, h])
            }
            Shape::Rod { r, h } => ([-r, -r, 0.0], [r, r, h]),
            Shape::Ball { r } => ([-r; 3], [r; 3]),
            Shape::Ring { far, r } => ([-far - r, -r, -far - r], [far + r, r, far + r]),
            Shape::Cone { r, top, h } => ([-r.max(top), 0.0, -r.max(top)], [r.max(top), h, r.max(top)]),
        };
        let ends = [low, high].map(|[x, y, z]| {
            let (x, y, z) = (x + self.x, y + self.y, z + self.off);
            match self.plane {
                0 => [x, y, z],
                1 => [x, z, -y],
                _ => [z, y, -x],
            }
        });
        [f64::min, f64::max].map(|pick: fn(f64, f64) -> f64| [0, 1, 2].map(|i| pick(ends[0][i], ends[1][i])))
    }

    /// The largest radius of its round faces.
    fn radius(&self) -> f64 {
        match self.shape {
            Shape::Box { .. } => 0.0,
            Shape::Rod { r, .. } | Shape::Ball { r } => r,
            Shape::Ring { far, r } => far + r,
            Shape::Cone { r, top, .. } => r.max(top),
        }
    }
}

impl Part {
    fn radius(&self) -> f64 {
        self.steps.iter().map(|s| s.radius()).fold(0.0, f64::max)
    }
}

fn made(script: &str) -> Result<Model, (String, String)> {
    let empty = Model::new(Document::new("random", Units::Millimetres)).expect("an empty document evaluates");
    let headless = Arc::new(Headless::new(empty, false));
    let host: Arc<dyn Host> = headless.clone();
    let mut report = execute(&host, Job::Script(script), &Options::default());
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let error = report["error"].take();
    if report["ok"] == true { Ok(headless.model()) } else { Err((text(&error["code"]), text(&error["message"]))) }
}

fn check(seed: u64) -> Came {
    let mut came = Came::default();
    let mut part = Part::of(seed);
    match made(&part.script()) {
        Ok(model) => {
            for body in model.bodies() {
                closes(&part, body.brep(), &mut came);
                stays_in_its_box(&part, body.brep(), &mut came);
            }
            fills_what_it_says(&part, &model, &mut came);
            measures_the_same_when_finer(&model, &mut came);
            comes_back(&model, &mut came);
            is_kept(&model, &mut came);
        }
        Err((_, why)) if why.contains(NOTHING_THERE) => {
            came.missed = true;
            if !misses(&part) {
                came.wrong(Sign::Other, why);
            }
        }
        Err((code, why)) => came.failed(&code, &why),
    }
    came.keep(part.script(), (0, 0));
    // The same with the last tools as bodies of their own, which the kernel can then combine every way.
    let apart = part.steps.len() - if part.steps.len() > 2 { 2 } else { 1 };
    part.steps[apart..].iter_mut().for_each(|s| s.op = How::New);
    let before = came.count();
    match made(&part.script()) {
        Ok(model) => {
            let bodies: Vec<&Solid> = model.bodies().iter().map(|b| &*b.solid).collect();
            let (base, tools) = bodies.split_at(bodies.len() - (part.steps.len() - apart));
            for solid in base {
                sums(solid, tools[0], &mut came);
                if let [one, two] = tools {
                    order(solid, one, two, &mut came);
                }
            }
        }
        // The part itself has told of what is before the last tools.
        Err((_, why)) if why.contains(NOTHING_THERE) => {}
        Err((code, why)) => came.failed(&code, &why),
    }
    came.keep(part.script(), before);
    came
}

/// How far facets can be from a face with this radius: the height of a chord, and of two where it is
/// round both ways.
fn height(radius: f64) -> f64 {
    2.0 * radius * (1.0 - (PI / TURN).cos())
}

/// The solid as it is exported, with its points moved to their exact places: the mesh as in an STL file
/// and the faces, edges and vertices as in a STEP file. The kernel's own check has seen neither.
fn closes(part: &Part, b: &Brep, came: &mut Came) {
    // How often each edge is walked forwards and backwards.
    let mut sides: BTreeMap<(u32, u32), [u32; 2]> = BTreeMap::new();
    let (mut volume, mut folded, mut round) = (0.0, 0.0, 0.0);
    for (corners, facet) in b.solid.triangles() {
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let (p, q) = (corners[i], corners[j]);
            sides.entry((p.min(q), p.max(q))).or_default()[usize::from(p > q)] += 1;
        }
        let [p, q, r] = corners.map(|i| b.solid.points[i as usize]);
        let turned = (q - p).cross(r - p) * 0.5;
        volume += (p - b.solid.points[0]).dot(turned) / 3.0;
        let face = &b.solid.faces[b.solid.facets[facet as usize].face as usize];
        if !face.surface.is_plane() {
            round += turned.len();
        } else if turned.dot(face.normal(p)) < 0.0 {
            folded += turned.len();
        }
    }
    let open = sides.values().filter(|ways| **ways != [1, 1]).count();
    if open > 0 {
        came.wrong(Sign::Mesh, format!("the mesh does not close at {open} edges"));
    }
    came.differ(Sign::Mesh, "a flat face folds over itself: cm² of it, and none", folded, 0.0, NEAR);
    let radius = part.radius();
    let near = NEAR + round * height(radius) / b.volume.max(1.0);
    came.differ(Sign::Other, "volume of the faces and of the mesh", b.volume, volume, near);

    let mut used = vec![[0, 0]; b.edges.len()];
    for ring in b.faces.iter().flat_map(|f| &f.loops) {
        let ends = |&(e, forward): &(u32, bool)| {
            let [a, z] = b.edges[e as usize].vertices;
            if forward { (a, z) } else { (z, a) }
        };
        let next = ring.iter().cycle().skip(1);
        if ring.iter().zip(next).any(|(a, z)| ends(a).1 != ends(z).0) {
            came.wrong(Sign::Other, "the edges round a face do not close");
        }
        ring.iter().for_each(|&(e, forward)| used[e as usize][usize::from(forward)] += 1);
    }
    if used.iter().any(|ways| *ways != [1, 1]) {
        came.wrong(Sign::Other, "an edge does not have one face on each side");
    }
}

/// A body is no larger than what it was made from, and its box is as large as the body.
fn stays_in_its_box(part: &Part, b: &Brep, came: &mut Came) {
    let [mut low, mut high] = part.steps[0].within();
    for step in &part.steps[1..] {
        let [from, to] = step.within();
        for i in 0..3 {
            match step.op {
                How::New | How::Join => (low[i], high[i]) = (low[i].min(from[i]), high[i].max(to[i])),
                How::Cut => {}
                How::Intersect => (low[i], high[i]) = (low[i].max(from[i]), high[i].min(to[i])),
            }
        }
    }
    // Where faces nearly touch, an edge runs far past the points of its facets, so there are more of it.
    let along = b.edges.iter().flat_map(|e| {
        let on = e.faces.map(|f| *b.surface(f as usize));
        let steps = if e.kind() == "Line3D" { 1 } else { 40 };
        let between = move |w: &[V3]| {
            let (from, to) = (w[0], w[1]);
            (1..steps).map(move |i| settle(from.lerp(to, f64::from(i) / f64::from(steps)), &on)).collect::<Vec<_>>()
        };
        e.points.windows(2).flat_map(between)
    });
    let corners = Bounds::of(b.solid.points.iter().copied().chain(along));
    let sides = |b: &Bounds| (b.min.array(), b.max.array());
    let ((min, max), (least, most)) = (sides(&b.bounds), sides(&corners));
    let over = (0..3).map(|i| (low[i] - min[i]).max(max[i] - high[i])).fold(0.0, f64::max);
    if over > SAME {
        came.wrong(Sign::Box, format!("the box reaches {over:.1e} cm past what the body was made from"));
    }
    let out = (0..3).map(|i| (min[i] - least[i]).max(most[i] - max[i])).fold(0.0, f64::max);
    if out > SAME {
        came.wrong(Sign::Box, format!("an edge of the body runs {out:.1e} cm outside of the box"));
    }
    // Between its corners a round face reaches out by the height of a facet.
    let over = (0..3).map(|i| (least[i] - min[i]).max(max[i] - most[i])).fold(0.0, f64::max);
    if over > height(part.radius()) + NEAR {
        came.wrong(Sign::Box, format!("the box reaches {over:.1e} cm past the body's own edges"));
    }
}

/// Whether a point is in what these steps make, by the numbers alone. None where it is closer to a
/// face than the facets are.
fn there(steps: &[Step], p: [f64; 3]) -> Option<bool> {
    let radius = steps.iter().map(|s| s.radius()).fold(0.0, f64::max);
    let mut there = false;
    for step in steps {
        let out = step.outside(p);
        if out.abs() < height(radius) + NEAR {
            return None;
        }
        there = match step.op {
            How::New | How::Join => there || out < 0.0,
            How::Cut => there && out > 0.0,
            How::Intersect => there && out < 0.0,
        };
    }
    Some(there)
}

/// Points in the box round all the steps, whatever was made of them.
fn points(part: &Part, count: usize) -> impl Iterator<Item = [f64; 3]> {
    let mut dice = Dice::new(!part.seed);
    let boxes = || part.steps.iter().map(|s| s.within());
    let low = [0, 1, 2].map(|i| boxes().map(|b| b[0][i]).fold(f64::INFINITY, f64::min));
    let high = [0, 1, 2].map(|i| boxes().map(|b| b[1][i]).fold(f64::NEG_INFINITY, f64::max));
    (0..count).map(move |_| [0, 1, 2].map(|i| dice.within(low[i], high[i])))
}

/// Material is where the numbers put it, and nowhere else: a shell goes round a point in it once.
fn fills_what_it_says(part: &Part, model: &Model, came: &mut Came) {
    let meshes: Vec<_> = model.bodies().iter().map(|b| (&b.brep().solid, b.brep().solid.triangles())).collect();
    for at in points(part, 100) {
        let Some(there) = there(&part.steps, at) else { continue };
        let mut turns = 0.0;
        for (solid, triangles) in &meshes {
            for (corners, _) in triangles {
                let [a, b, c] = corners.map(|i| solid.points[i as usize] - V3::from(at));
                let (x, y, z) = (a.len(), b.len(), c.len());
                let bottom = x * y * z + a.dot(b) * z + b.dot(c) * x + c.dot(a) * y;
                turns += a.dot(b.cross(c)).atan2(bottom) / TAU;
            }
        }
        if turns.is_nan() || (turns - f64::from(u8::from(there))).abs() > 1e-6 {
            came.wrong(Sign::Place, format!("the bodies go round {at:?} {turns:.3} times, where there is {there}"));
            return;
        }
    }
}

/// Whether a cut or an intersection of the part does come upon nothing, as far as points can tell.
fn misses(part: &Part) -> bool {
    let points: Vec<_> = points(part, 4000).collect();
    (1..part.steps.len()).filter(|&i| part.steps[i].op != How::Join).any(|i| {
        let tool = [Step { op: How::New, ..part.steps[i] }];
        !points.iter().any(|&p| there(&part.steps[..i], p) == Some(true) && there(&tool, p) == Some(true))
    })
}

/// What a model measures does not depend on how fine its facets are.
fn measures_the_same_when_finer(model: &Model, came: &mut Came) {
    let total = |m: &Model| m.bodies().iter().fold((0.0, 0.0), |(v, a), b| (v + b.brep().volume, a + b.brep().area));
    let fine = model.dividing(FINE).and_then(|(fine, lost)| match lost.into_iter().next() {
        Some((_, why)) => Err(why),
        None => Ok(fine),
    });
    match fine {
        Err(e) if refuses(e.code, &e.message) => came.refused.push(format!("with finer facets, {e}")),
        Err(e) => came.wrong(Sign::Volume, format!("with finer facets, {e}")),
        Ok(fine) => {
            let (here, there) = (total(model), total(&fine));
            came.differ(Sign::Volume, "volume, and that with finer facets", here.0, there.0, NEAR);
            came.differ(Sign::Area, "area, and that with finer facets", here.1, there.1, NEAR);
        }
    }
}

/// The document says all of it. Read from its text it is the same, and read from its outline too, which
/// works it out again to the same measures, to the last digit.
fn comes_back(model: &Model, came: &mut Came) {
    let text = model.doc.to_json();
    if Document::from_json(&text).map_or(true, |doc| doc.to_json() != text) {
        came.wrong(Sign::Other, "the document's text reads as another document");
    }
    let measures = |m: &Model| m.bodies().iter().map(|b| [b.brep().volume, b.brep().area]).collect::<Vec<_>>();
    match Model::from_outline(&model.outline()) {
        Err(e) => came.wrong(Sign::Other, format!("the outline does not read: {e}")),
        Ok((back, notes)) => {
            if !notes.is_empty() || back.doc.to_json() != text {
                came.wrong(Sign::Other, format!("the outline reads as another document: {notes:?}"));
            }
            if measures(&back) != measures(model) {
                came.wrong(
                    Sign::Other,
                    format!("worked out again it measures {:?}, not {:?}", measures(&back), measures(model)),
                );
            }
        }
    }
}

/// A design that was kept is to the last bit what its text works out to, also when one goes on from it.
fn is_kept(model: &Model, came: &mut Came) {
    let bytes = |model: &Model| {
        // It tells of the bodies after every feature, and has those worked out that are not kept.
        let _ = model.outline();
        model.packed()
    };
    let read_back = |model: &Model| {
        let text = model.doc.to_json();
        let again = bytes(&Document::from_json(&text).ok().and_then(|doc| Model::new(doc).ok())?)?;
        let afresh = model.afresh().ok()?;
        let back = Model::unpacked(&text, &afresh.packed()?)?;
        [&afresh, &back].iter().all(|model| bytes(model).as_ref() == Some(&again)).then_some(back)
    };
    let Some(back) = read_back(model) else {
        return came.wrong(Sign::Other, "kept, it is not what its text works out to");
    };
    for at in ["0", "all.length - 1"] {
        let headless = Arc::new(Headless::new(back.clone(), false));
        let host: Arc<dyn Host> = headless.clone();
        let change = "p.expression = `(${p.expression}) * 1.01`";
        let script = format!("const all = design.allParameters.toArray(), p = all[{at}]; {change}");
        // Where that is refused, the part is as it was.
        execute(&host, Job::Script(&script), &Options::default());
        if read_back(&headless.model()).is_none() {
            came.wrong(Sign::Other, format!("kept and then changed at {at}, it is not what its text works out to"));
        }
    }
}

fn volume(solid: &Solid) -> f64 {
    if solid.is_empty() { 0.0 } else { Brep::of(solid).volume }
}

/// What a tool takes away and what it leaves are the whole, and two joined are both without what they
/// share.
fn sums(a: &Solid, b: &Solid, came: &mut Came) {
    let [shared, left, rest, joined] =
        [(a, b, Op::Intersection), (a, b, Op::Difference), (b, a, Op::Difference), (a, b, Op::Union)]
            .map(|(a, b, op)| came.combined(a, b, op).map(|s| volume(&s)));
    let (whole, tool) = (volume(a), volume(b));
    let Some(shared) = shared else { return };
    for (what, sum, of) in [
        ("what a cut leaves and takes, and the whole", left, whole),
        ("what is left of the tool and is shared, and the tool", rest, tool),
        ("the joined and the shared, and both", joined, whole + tool),
    ] {
        if let Some(sum) = sum {
            came.differ(Sign::Other, what, sum + shared, of, NEAR);
        }
    }
}

/// Two cuts leave the same in either order. One order can be refused by itself, where the solid between
/// the cuts would touch itself.
fn order(a: &Solid, one: &Solid, two: &Solid, came: &mut Came) {
    let mut cut = |x, y| came.combined(a, x, Op::Difference).and_then(|left| came.combined(&left, y, Op::Difference));
    let (Some(x), Some(y)) = (cut(one, two), cut(two, one)) else { return };
    let measured = |s: &Solid| {
        if s.is_empty() {
            (0.0, 0.0, 0)
        } else {
            let b = Brep::of(s);
            (b.volume, b.area, b.faces.len())
        }
    };
    let (x, y) = (measured(&x), measured(&y));
    came.differ(Sign::Order, "volume after two cuts in either order", x.0, y.0, NEAR);
    came.differ(Sign::Order, "area after two cuts in either order", x.1, y.1, NEAR);
    if x.2 != y.2 {
        came.wrong(Sign::Order, format!("two cuts leave {} faces, and {} in the other order", x.2, y.2));
    }
}

#[test]
fn random_parts_come_out_right() {
    let by_hand = std::env::var("SEEDS").ok().map(|range| {
        let ends = range.split_once("..").and_then(|(from, to)| Some(from.parse().ok()?..to.parse().ok()?));
        ends.expect("SEEDS is a range, such as 1000..3000").collect::<Vec<u64>>()
    });
    let seeds = by_hand.clone().unwrap_or_else(|| FEW.iter().map(|(seed, _)| *seed).collect());
    let next = AtomicUsize::new(0);
    let all = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(&seed) = seeds.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let came = catch_unwind(|| check(seed)).unwrap_or_else(|_| Came {
                        wrong: vec![(Sign::Other, "it panicked".into())],
                        scripts: vec![Part::of(seed).script()],
                        ..Came::default()
                    });
                    all.lock().unwrap().insert(seed, came);
                }
            });
        }
    });

    let (mut right, mut missed, mut as_known) = (0, 0, 0);
    let (mut wrong, mut refused, mut told) = (Vec::new(), Vec::new(), String::new());
    for (seed, came) in all.into_inner().unwrap() {
        let known: Vec<_> = KNOWN.iter().filter(|(_, _, seeds)| seeds.contains(&seed)).collect();
        let listed = |sign: &Sign| known.iter().any(|(_, signs, _)| signs.contains(sign));
        let what: Vec<&str> =
            came.wrong.iter().map(|(_, what)| &**what).chain(came.refused.iter().map(|r| &**r)).collect();
        let what = format!("seed {seed}: {}", what.join("\n  "));
        let fails = !came.wrong.iter().all(|(sign, _)| listed(sign));
        if fails || (by_hand.is_none() && !came.refused.is_empty()) {
            told += &format!("\n{what}\n{}", came.scripts.concat());
        }
        if !came.refused.is_empty() {
            refused.push(seed);
        }
        if fails {
            wrong.push(seed);
        } else if !came.wrong.is_empty() {
            as_known += 1;
            println!("known, {what}\n{}", came.scripts.concat());
        } else if !came.refused.is_empty() {
            println!("refused, {what}");
        } else {
            for (why, ..) in &known {
                println!("seed {seed} comes out right now. Take it out of KNOWN: {why}");
            }
            if came.missed { missed += 1 } else { right += 1 }
        }
    }
    println!(
        "{} random parts: {right} right, {missed} that cut or intersect nothing, {} refused in part or whole, \
         {as_known} wrong as known, {} wrong",
        seeds.len(),
        refused.len(),
        wrong.len()
    );
    assert!(wrong.is_empty(), "{} random parts come out wrong: {wrong:?}\n{told}", wrong.len());
    assert!(by_hand.is_some() || refused.is_empty(), "Random parts are refused that were not: {refused:?}\n{told}");
}
