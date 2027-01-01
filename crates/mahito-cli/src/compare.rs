//! Whether two programs came to the same shapes, threads and densities.

use std::sync::Arc;

use mahito_kernel::{Bounds, Nurbs, Surface, V3};
use serde_json::Value as Json;

/// Fusion measures a body with free-form edges to about this part of its value.
const NEAR: f64 = 5e-4;
/// The most faces listed for a body on each side.
const LISTED: usize = 4;
/// How far the radius of a thread may be off, in centimetres. Mahito and Fusion round the same standard,
/// each in its own way, so some threads are a few thousandths of a millimetre wider in one of them:
/// 3/4-10 UNC 2A for one.
const ROUNDED: f64 = 1e-3;
/// What Fusion's numbers and Mahito's are the same to, in centimetres.
const SAME: f64 = 2e-6;

/// The radii a thread that both designs have is as wide as, here and in Fusion.
pub type Widths = Vec<(f64, f64)>;

/// What a body is compared by besides its faces.
const MEASURES: [&str; 5] = ["volume", "area", "centre", "min", "max"];

/// Whether two bodies measured with `each_face` are the same shape in the same place.
pub fn same_body(a: &Json, b: &Json) -> bool {
    let (p, q) = (faces(a), faces(b));
    let (alone, others) = unmatched(&p, &q, &Vec::new());
    MEASURES.iter().all(|key| same(&a[key], &b[key])) && !p.is_empty() && alone.is_empty() && others.is_empty()
}

/// Whether they are made of the same, by its name and its density.
pub fn same_material(a: &Json, b: &Json) -> bool {
    a["material"] == b["material"] && same_density(a, b)
}

/// The mass itself does not tell of a small body: what it weighs is less than numbers may differ by.
fn kg_per_m3(body: &Json) -> Option<f64> {
    // A surface weighs nothing.
    let volume = body["volume"].as_f64().filter(|volume| *volume != 0.0)?;
    Some(body["mass"].as_f64()? / volume * 1e6)
}

/// A density in as many digits as show that two are not the same.
fn shown(density: f64) -> f64 {
    format!("{density:.7e}").parse().unwrap_or(density)
}

pub fn near_density(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.max(b)
}

fn same_density(a: &Json, b: &Json) -> bool {
    match (kg_per_m3(a), kg_per_m3(b)) {
        (Some(a), Some(b)) => near_density(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// The faces that only one of two bodies has, in words, for each of the two.
pub fn alone(a: &Json, b: &Json) -> [Option<String>; 2] {
    let (p, q) = (faces(a), faces(b));
    let (here, there) = unmatched(&p, &q, &Vec::new());
    [here, there].map(|faces| (!faces.is_empty()).then(|| told(faces)))
}

/// One thing that differs between two lists of bodies.
pub struct Difference {
    pub body: String,
    /// Whether a body of ours has another shape in Fusion, or is not there.
    pub shape: bool,
    /// The difference in words, with the name of the body.
    pub told: String,
}

/// What differs between two lists of bodies measured with `each_face`. Nothing if they are the same.
///
/// Edges are left out: Fusion divides some where they cross the seam of a cylinder or a torus, so
/// their number can differ for the same shape.
pub fn bodies(ours: &Json, theirs: &Json, widths: &Widths) -> Vec<Difference> {
    // A cut that takes all of a body away leaves an empty one in Fusion.
    let empty = |body: &Json| body["volume"].as_f64() == Some(0.0) && body["each_face"] == Json::Array(Vec::new());
    let list = |json: &Json| -> Vec<Json> {
        json.as_array().into_iter().flatten().filter(|body| !empty(body)).cloned().collect()
    };
    let (ours, mut theirs) = (list(ours), list(theirs));
    let mut out = Vec::new();
    let mut say = |body: &str, shape: bool, told: String| out.push(Difference { body: body.into(), shape, told });
    for body in &ours {
        let name = body["body"].as_str().unwrap_or_default();
        match theirs.iter().position(|other| other["body"] == body["body"]) {
            None => say(name, true, format!("{name} is not in Fusion's design.")),
            Some(i) => {
                let other = theirs.remove(i);
                let (here, there) = (faces(body), faces(&other));
                let room = room(body, &here, widths);
                for (key, room) in MEASURES.into_iter().zip(room) {
                    if !near(&body[key], &other[key], room) {
                        say(
                            name,
                            true,
                            format!("{name}: its {key} is {} here and {} in Fusion.", body[key], other[key]),
                        );
                    }
                }
                // Two names for what weighs the same make no difference.
                if !same_density(body, &other) {
                    let of = |body: &Json| match kg_per_m3(body).map(shown) {
                        Some(d) => format!("{} of {d} kg/m³", body["material"].as_str().unwrap_or("something")),
                        None => "nothing known".into(),
                    };
                    say(
                        name,
                        false,
                        format!("{name}: it is made of {} here and of {} in Fusion.", of(body), of(&other)),
                    );
                }
                for (faces, place) in [(&here, "here"), (&there, "in Fusion")] {
                    if faces.is_empty() {
                        say(
                            name,
                            false,
                            format!("{name}: its faces are not known {place}, so they were not compared."),
                        );
                    }
                }
                if here.is_empty() || there.is_empty() {
                    continue;
                }
                let (here, there) = unmatched(&here, &there, widths);
                for (alone, place) in [(here, "here"), (there, "in Fusion")] {
                    if !alone.is_empty() {
                        say(name, true, format!("{name}: only {place} it has {}.", told(alone)));
                    }
                }
            }
        }
    }
    for body in &theirs {
        let name = body["body"].as_str().unwrap_or_default();
        say(name, false, format!("{name} is only in Fusion's design."));
    }
    out
}

#[derive(Debug)]
struct Face<'a> {
    kind: &'a str,
    /// None for one Mahito has no such surface for.
    surface: Option<Surface>,
    /// Points of a face that is on none of the simple surfaces.
    points: Vec<V3>,
    area: f64,
    centre: V3,
    /// A point of it and the way it looks there, if it is of a surface body.
    looks: Option<[V3; 2]>,
    /// Whether it has an edge that is no line, circle or ellipse.
    free: bool,
    /// The radii of the threads it goes along, and how much larger it is for each centimetre more.
    beside: Vec<[f64; 2]>,
}

/// The radii that the threads of both designs have in each, where they are not the same.
pub fn widths(ours: &Json, theirs: &Json) -> Widths {
    let list = |json: &Json| json.as_array().cloned().unwrap_or_default();
    let is = |t: &Json| ["type", "designation", "class", "inside"].map(|key| t[key].clone());
    let radius = |t: &Json| t["diameter"].as_f64().unwrap_or(f64::NAN) * 0.5;
    let mut out = Widths::new();
    for (a, b) in list(ours).iter().flat_map(|a| list(theirs).into_iter().map(move |b| (a.clone(), b))) {
        let pair = (radius(&a), radius(&b));
        let off = (pair.0 - pair.1).abs();
        if is(&a) == is(&b) && off > SAME && off <= ROUNDED && !out.contains(&pair) {
            out.push(pair);
        }
    }
    out
}

/// How much more the volume, area, centre and extent of a body may differ, for the threads on it.
fn room(body: &Json, faces: &[Face], widths: &Widths) -> [f64; 5] {
    let corner = |key: &str| serde_json::from_value::<[f64; 3]>(body[key].clone()).ok().map(V3::from);
    let size = corner("min").zip(corner("max")).map_or(0.0, |(a, b)| a.dist(b));
    let (mut volume, mut area, mut off) = (0.0, 0.0, 0.0_f64);
    for face in faces {
        let (by, more) = face.moves(widths, |w| w.0);
        // The thread, and the chamfer or fillet at its end. A flat one stays in its plane.
        if !matches!(face.surface, Some(Surface::Plane { .. })) {
            volume += by * face.area;
        }
        area += more + face.widens(by);
        off = off.max(by);
    }
    let whole = body["volume"].as_f64().filter(|whole| *whole != 0.0).unwrap_or(f64::INFINITY);
    [volume, area, volume / whole * size, off, off]
}

impl Face<'_> {
    /// How far the threads it goes along are off, and how much of its area that makes at most. `side`
    /// tells which of the two radii is this one's.
    fn moves(&self, widths: &Widths, side: impl Fn(&(f64, f64)) -> f64) -> (f64, f64) {
        let mut out = (0.0_f64, 0.0);
        for [radius, along] in &self.beside {
            for w in widths.iter().filter(|w| (side(w) - radius).abs() < SAME) {
                let by = (w.0 - w.1).abs();
                // Twice, for a chamfer or fillet that is longer than the thread is thick.
                out = (out.0.max(by), out.1 + 2.0 * by * along);
            }
        }
        out
    }

    /// How much more of it there is all round when its radius is that much larger.
    fn widens(&self, by: f64) -> f64 {
        if let Some(Surface::Cylinder { r, .. }) = self.surface { self.area * by / r } else { 0.0 }
    }
}

fn faces(body: &Json) -> Vec<Face<'_>> {
    let point = |json: &Json| serde_json::from_value::<[f64; 3]>(json.clone()).ok().map(V3::from);
    let read = |face| {
        let face: &Json = face;
        let kind = face["kind"].as_str().unwrap_or("unknown");
        let (told, nan) = (&face["surface"], V3::from([f64::NAN; 3]));
        let surface = point(&told["at"]).zip(point(&told["along"])).and_then(|(o, axis)| {
            let size = |i: usize| told["sizes"][i].as_f64();
            Some(match kind {
                "Plane" => Surface::Plane { o, n: axis },
                "Cylinder" => Surface::Cylinder { o, axis, r: size(0)? },
                "Cone" => Surface::Cone { o, axis, half: size(0)? },
                "Sphere" => Surface::Sphere { o, r: size(0)? },
                "Torus" => Surface::Torus { o, axis, major: size(0)?, minor: size(1)? },
                _ => return None,
            })
        });
        let surface = surface.or_else(|| free_form(told));
        let points = told["points"].as_array().into_iter().flatten().filter_map(point).collect();
        let (area, centre) = (face["area"].as_f64().unwrap_or(f64::NAN), point(&face["centre"]).unwrap_or(nan));
        let beside = serde_json::from_value(face["beside"].clone()).unwrap_or_default();
        let looks = point(&face["looks"][0]).zip(point(&face["looks"][1])).map(|(at, normal)| [at, normal]);
        Face { kind, surface, points, area, centre, looks, free: face["free"] != false, beside }
    };
    body["each_face"].as_array().into_iter().flatten().map(read).collect()
}

/// The B-spline surface a face says it is on.
fn free_form(told: &Json) -> Option<Surface> {
    let read = |json: &Json| serde_json::from_value::<Vec<f64>>(json.clone()).ok();
    let control: Vec<[f64; 3]> = serde_json::from_value(told["control"].clone()).ok()?;
    let weights = read(&told["weights"]).unwrap_or_else(|| vec![1.0; control.len()]);
    let degree = serde_json::from_value(told["degree"].clone()).ok()?;
    let knots = [read(&told["knots"][0])?, read(&told["knots"][1])?];
    let surface = Nurbs::new(degree, knots, control.into_iter().map(V3::from).collect(), weights);
    Some(Surface::Free(Arc::new(surface.ok()?)))
}

/// Whether two faces are on the same surface. Free-form ones have other control points and end in
/// other places in each program, so what is asked is whether the points of one are on the other.
fn same_surface(a: &Face, b: &Face) -> bool {
    if a.points.is_empty() && b.points.is_empty() {
        return a.surface.as_ref().zip(b.surface.as_ref()).is_some_and(|(a, b)| a.same(b).is_some());
    }
    // Fusion makes a B-spline that is only as near to a round section as this.
    let near = NEAR * Bounds::of(a.points.iter().chain(&b.points).copied()).size();
    let on = |face: &Face, other: &Face| {
        let surface = other.surface.as_ref().filter(|_| !face.points.is_empty())?;
        Some(face.points.iter().all(|p| surface.dist(*p).abs() <= near))
    };
    let (one, two) = (on(a, b), on(b, a));
    (one.is_some() || two.is_some()) && one != Some(false) && two != Some(false)
}

/// Whether two faces on the same surface look to the same side of it. Of a solid that is not told, as it is always out.
fn same_side(a: &Face, b: &Face) -> bool {
    let (Some(surface), Some(one), Some(two)) = (&a.surface, a.looks, b.looks) else { return true };
    let along = |[at, normal]: [V3; 2]| surface.normal(at).dot(normal) > 0.0;
    along(one) == along(two)
}

/// Where the surface lies is exact in both programs. How far the face reaches on it is not in
/// Fusion, for one with a free-form edge: up to 6 % of its area, and the centre 6 % of its size, or
/// more for a face of a hundredth of a millimetre. The others are off by 1 in 70 000 at most.
///
/// A thread both have may be wider in one, by `widths`, and the faces round it follow.
fn same_face(a: &Face, b: &Face, widths: &Widths) -> bool {
    let (part, reach) = if a.free || b.free { (0.1, 5e-4) } else { (1e-4, 1e-6) };
    let area = a.area.max(b.area);
    let ((by, more), (other, _)) = (a.moves(widths, |w| w.0), b.moves(widths, |w| w.1));
    // One that goes along a thread on one side only has nothing to follow.
    let (by, more) = if other > 0.0 { (by, more) } else { (0.0, 0.0) };
    let near = |centre: V3| centre.dist(b.centre) <= part * area.sqrt() + reach + 2.0 * by + more / area.sqrt();
    let follow = || a.surface.as_ref().zip(b.surface.as_ref()).is_some_and(|(a, b)| follows(a, b, by, widths));
    (same_surface(a, b) || follow())
        && same_side(a, b)
        && (a.area - b.area).abs() <= part * area + 1e-9 + more + a.widens(by)
        && (near(a.centre) || in_ring(a).is_some_and(near))
}

/// Whether two surfaces are the same but for a thread that is `by` wider: the thread itself, or the
/// chamfer or fillet at its end or the tip of its hole, which keep their size.
fn follows(a: &Surface, b: &Surface, by: f64, widths: &Widths) -> bool {
    let moved = match (a, b) {
        _ if by == 0.0 => a.clone(),
        (&Surface::Cylinder { o, axis, r }, &Surface::Cylinder { r: other, .. })
            if widths.iter().any(|w| (w.0 - r).abs() < SAME && (w.1 - other).abs() < SAME) =>
        {
            Surface::Cylinder { o, axis, r: other }
        }
        (&Surface::Cone { o, axis, half }, &Surface::Cone { o: other, .. }) => {
            let along = (other - o).dot(axis);
            if along.abs() > by / half.tan() + SAME {
                return false;
            }
            Surface::Cone { o: o + axis * along, axis, half }
        }
        (&Surface::Torus { o, axis, major, minor }, &Surface::Torus { major: other, .. })
            if (major - other).abs() <= by + SAME =>
        {
            Surface::Torus { o, axis, major: other, minor }
        }
        _ => a.clone(),
    };
    moved.same(b).is_some()
}

/// The middle of a torus face mirrored in the plane of its ring. Fusion gives that one for a hollow
/// face that does not go all the way round: +0.31831 for a groove of radius 0.5 round a bend of 2 with
/// its top at 0, whose own points average -0.31839. The volume, the area and the middle of the body
/// still tell a groove on the wrong side.
fn in_ring(face: &Face) -> Option<V3> {
    let Some(Surface::Torus { o, axis, .. }) = face.surface else { return None };
    let axis = axis.unit();
    Some(face.centre - axis * (2.0 * axis.dot(face.centre - o)))
}

/// The faces on each side that are left when as many as can be are paired with one that is the same.
/// They come in another order in each program. A face can be near enough to several, so one that
/// finds its match taken asks the face that has it to take another.
fn unmatched<'a>(
    ours: &'a [Face<'a>],
    theirs: &'a [Face<'a>],
    widths: &Widths,
) -> (Vec<&'a Face<'a>>, Vec<&'a Face<'a>>) {
    fn find(i: usize, near: &[Vec<usize>], asked: &mut [bool], taken: &mut [Option<usize>]) -> bool {
        for &j in &near[i] {
            if !std::mem::replace(&mut asked[j], true) && taken[j].is_none_or(|by| find(by, near, asked, taken)) {
                taken[j] = Some(i);
                return true;
            }
        }
        false
    }
    let near: Vec<Vec<usize>> =
        ours.iter().map(|a| (0..theirs.len()).filter(|&j| same_face(a, &theirs[j], widths)).collect()).collect();
    let mut taken = vec![None; theirs.len()];
    let alone = (0..ours.len()).filter(|&i| !find(i, &near, &mut vec![false; theirs.len()], &mut taken));
    let alone = alone.map(|i| &ours[i]).collect();
    (alone, theirs.iter().zip(&taken).filter(|(_, by)| by.is_none()).map(|(face, _)| face).collect())
}

/// The smallest first: they are the ones that moved, and the large ones around them follow.
fn told(mut faces: Vec<&Face>) -> String {
    faces.sort_by(|a, b| a.area.total_cmp(&b.area));
    let tell = |face: &&Face| {
        let at = face.centre.array().map(|v| format!("{:.3}", v * 10.0 + 0.0)).join(", ");
        let radius = match face.surface {
            Some(Surface::Cylinder { r, .. } | Surface::Sphere { r, .. }) => {
                format!(" with a radius of {:.4} mm", r * 10.0)
            }
            _ => String::new(),
        };
        let a = if face.kind.starts_with(['E', 'u']) { "an" } else { "a" };
        format!("{a} {} face of {:.4} mm²{radius} around ({at}) mm", face.kind, face.area * 100.0)
    };
    let mut out: Vec<String> = faces.iter().take(LISTED).map(tell).collect();
    if faces.len() > LISTED {
        out.push(format!("{} more", faces.len() - LISTED));
    }
    out.join(", ")
}

/// What differs between two lists of threads, in words: a shape does not show which thread it has.
pub fn threads(ours: &Json, theirs: &Json) -> Vec<String> {
    let list = |json: &Json| json.as_array().cloned().unwrap_or_default();
    // A tapped hole's has a name with a number that only counts there.
    let name = |t: &Json| match t["hole"].as_str() {
        Some(hole) => format!("The thread of {hole}"),
        None => t["name"].as_str().unwrap_or_default().to_owned(),
    };
    let told =
        ["type", "designation", "class", "inside", "hand", "full_length", "length", "offset", "from", "suppressed"];
    let differing = |a: &Json, b: &Json| told.into_iter().filter(|key| !same(&a[key], &b[key])).collect::<Vec<_>>();
    let mut theirs = list(theirs);
    let mut out = Vec::new();
    for thread in list(ours) {
        let called: Vec<usize> = (0..theirs.len()).filter(|i| name(&theirs[*i]) == name(&thread)).collect();
        // Two components can have one by the same name.
        match called.into_iter().min_by_key(|i| differing(&thread, &theirs[*i]).len()) {
            None => out.push(format!("{} is not in Fusion's design.", name(&thread))),
            Some(i) => {
                let other = theirs.remove(i);
                for key in differing(&thread, &other) {
                    out.push(format!(
                        "{}: its {key} is {} here and {} in Fusion.",
                        name(&thread),
                        thread[key],
                        other[key]
                    ));
                }
            }
        }
    }
    out.extend(theirs.iter().map(|t| format!("{} is only in Fusion's design.", name(t))));
    out
}

/// What differs between the construction planes, axes and points of two designs, in words.
pub fn construction(ours: &Json, theirs: &Json) -> Vec<String> {
    let list = |json: &Json| json.as_array().cloned().unwrap_or_default();
    let name = |it: &Json| it["name"].as_str().unwrap_or_default().to_owned();
    let lies =
        |a: &Json, b: &Json| ["at", "normal", "direction", "suppressed"].iter().all(|key| same(&a[key], &b[key]));
    let mut theirs = list(theirs);
    let mut out = Vec::new();
    for it in list(ours) {
        let called: Vec<usize> =
            (0..theirs.len()).filter(|i| theirs[*i]["kind"] == it["kind"] && name(&theirs[*i]) == name(&it)).collect();
        // Two components can have one by the same name, and the root is called otherwise there.
        match called.iter().find(|i| lies(&it, &theirs[**i])).or(called.first()) {
            None => out.push(format!("{} is not in Fusion's design.", name(&it))),
            Some(i) => {
                if !lies(&it, &theirs.remove(*i)) {
                    out.push(format!("{} lies elsewhere in Fusion, or looks another way.", name(&it)));
                }
            }
        }
    }
    out.extend(theirs.iter().map(|other| format!("{} is only in Fusion's design.", name(other))));
    out
}

fn same(a: &Json, b: &Json) -> bool {
    near(a, b, 0.0)
}

fn near(a: &Json, b: &Json, room: f64) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));
            (a - b).abs() <= NEAR * a.abs().max(b.abs()).max(1.0) + room
        }
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b, room)),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mahito_headless::Headless;
    use mahito_model::units::Units;
    use mahito_model::{Document, Model};
    use mahito_script::{Job, Options, execute};
    use serde_json::json;
    use std::sync::Arc;

    fn said(all: Vec<Difference>) -> Vec<String> {
        all.into_iter().map(|difference| difference.told).collect()
    }

    fn bodies(ours: &Json, theirs: &Json) -> Vec<String> {
        said(super::bodies(ours, theirs, &Widths::new()))
    }

    fn flat(area: f64, centre: [f64; 3]) -> Json {
        let surface = json!({ "at": centre, "along": [0, 0, 1], "sizes": [] });
        json!({ "kind": "Plane", "surface": surface, "area": area, "centre": centre, "free": false })
    }

    fn body(name: &str, volume: f64, faces: &[Json]) -> Json {
        json!({ "body": name, "volume": volume, "centre": [0.0, volume, 1e-9], "each_face": faces })
    }

    #[test]
    fn a_thread_differs_by_what_it_is_and_not_by_its_number() {
        let hole = |number: u32, class: &str| json!({ "name": format!("Hole1-Thread{number}"), "hole": "Hole1", "class": class });
        let on = |class: &str, from: f64| json!({ "name": "Thread1", "class": class, "from": [0, 0, from] });
        let ours = json!([hole(1, "6H"), on("6g", 1.0)]);
        assert_eq!(threads(&ours, &json!([on("6g", 1.0), hole(7, "6H")])), [""; 0]);
        let found = threads(&ours, &json!([hole(1, "5H"), on("6g", -1.0), { "name": "Thread2" }]));
        let wanted = [
            "The thread of Hole1: its class is \"6H\" here and \"5H\" in Fusion.",
            "Thread1: its from is [0,0,1.0] here and [0,0,-1.0] in Fusion.",
            "Thread2 is only in Fusion's design.",
        ];
        assert_eq!(found, wanted);
        assert_eq!(threads(&ours, &json!([hole(1, "6H")])), ["Thread1 is not in Fusion's design."]);
    }

    /// A shaft on a shoulder with a fillet, with a chamfer and a flat milled on it, and a plate with a
    /// countersunk and a blind hole: with 3/4-10 UNC 2A and 7/8-9 UNC 3B, or as wide as these numbers say.
    fn screws(wide: Option<[f64; 2]>) -> Json {
        let script = format!(
            r#"{}
            const wide = {}, [d, e] = wide ?? [19, 19.4]
            rod(0, 0, 1.5, "10 mm"); const s = sketch(flat(body(), "z", true)); circle(s, 0, 0, d / 20)
            extrude(smallest(s), "50 mm", JOIN); const shaft = body(), rim = (z) => shaft.edges.toArray().find((g) => Math.abs(g.length - Math.PI * d / 10) < 1e-6 && Math.abs(g.pointOnEdge.z - z) < 1e-6)
            chamfer([rim(6)], "1.5 mm"); fillet([rim(1)], "1 mm")
            const mill = sketch(YZ), at = (y, z) => mill.modelToSketchSpace(point(0, y, z)), [p, q] = [at(0.8, 3), at(2, 4)]; rect(mill, p.x, p.y, q.x, q.y)
            const cut = root.features.extrudeFeatures.createInput(prof(mill), CUT); cut.setSymmetricExtent(value("40 mm"), true); cut.participantBodies = [shaft]; root.features.extrudeFeatures.add(cut)
            const plate = box(10, 0, 40, 4, "30 mm").bodies.item(0), t = sketch(flat(plate, "z", true)), holes = root.features.holeFeatures
            const hole = (input, x) => {{ input.setPositionBySketchPoint(t.sketchPoints.add(t.modelToSketchSpace(point(x, 2, 3)))); input.setDistanceExtent(value("20 mm")); holes.add(input) }}
            hole(holes.createSimpleInput(value(`${{e}} mm`)), 12); hole(holes.createCountersinkInput(value(`${{e}} mm`), value("26 mm"), value("90 deg")), 37)
            if (!wide) {{
              thread(barrel(shaft, d / 20), screw("3/4-10 UNC", "2A", false))
              thread(plate.faces.toArray().filter((f) => f.geometry.surfaceType === C.SurfaceTypes.CylinderSurfaceType), screw("7/8-9 UNC", "3B", true))
            }}
            return {{ bodies: ma.measure({{ each_face: true }}), threads: ma.threads() }}"#,
            include_str!("../../../parity/lib.js"),
            json!(wide)
        );
        let model = Model::new(Document::new("screws", Units::Millimetres)).unwrap();
        let mut said =
            execute(&(Arc::new(Headless::new(model, false)) as _), Job::Script(&script), &Options::default());
        assert_eq!(said["ok"], true, "{}", said["error"]);
        said["result"].take()
    }

    /// What Fusion says when its threads are that wide, in millimetres.
    fn screws_there(ours: &Json, wide: [f64; 2]) -> Json {
        let mut theirs = screws(Some(wide));
        theirs["threads"] = ours["threads"].clone();
        for (i, d) in wide.into_iter().enumerate() {
            let was = ours["threads"][i]["diameter"].as_f64().unwrap();
            theirs["threads"][i]["diameter"] = json!(d / 10.0);
            for (body, other) in
                theirs["bodies"].as_array_mut().unwrap().iter_mut().zip(ours["bodies"].as_array().unwrap())
            {
                let pairs =
                    body["each_face"].as_array_mut().unwrap().iter_mut().zip(other["each_face"].as_array().unwrap());
                for (face, other) in pairs {
                    let along = other["beside"].as_array().cloned().unwrap_or_default();
                    let along = along.iter().filter(|b| (b[0].as_f64().unwrap() - was / 2.0).abs() < SAME);
                    let along: Vec<Json> = along.map(|b| json!([d / 20.0, b[1]])).collect();
                    if !along.is_empty() {
                        face["beside"] = json!(along);
                    }
                }
            }
        }
        theirs
    }

    /// Ours are 18.84172 and 19.34464 mm wide, and theirs 3 micrometres less.
    #[test]
    fn a_thread_may_be_rounded_otherwise() {
        let ours = screws(None);
        let found = |theirs: &Json| {
            said(super::bodies(&ours["bodies"], &theirs["bodies"], &widths(&ours["threads"], &theirs["threads"])))
        };
        let theirs = screws_there(&ours, [18.83872, 19.34164]);
        assert_eq!(found(&theirs), [""; 0]);
        assert_eq!(widths(&ours["threads"], &theirs["threads"]).len(), 2);

        // Another thread, or none, has nothing to say about it.
        let mut other = theirs.clone();
        other["threads"][0]["class"] = json!("3A");
        assert_eq!(found(&other).len(), 2, "{:?}", found(&other));
        other["threads"] = json!([]);
        assert_eq!(found(&other).len(), 4, "{:?}", found(&other));

        // Too far off, by 0.05 mm on the shaft and in the hole.
        for wide in [[18.84172 - 0.05, 19.34164], [18.83872, 19.34464 + 0.05]] {
            let found = found(&screws_there(&ours, wide));
            assert!(found.len() >= 2, "{found:?}");
        }
    }

    #[test]
    fn differences_are_told_by_name() {
        let block = |name: &str, volume: f64, side: f64| body(name, volume, &[flat(side, [0.0; 3])]);
        let ours = json!([block("a", 2.0, 6.0), block("b", 2.0, 6.0), block("c", 2.0, 6.0)]);
        let same = [block("c", 2.0005, 6.0), body("gone", 0.0, &[]), block("a", 2.0, 6.0), block("b", 2.0, 6.0)];
        assert_eq!(bodies(&ours, &json!(same)), [""; 0]);
        let found = bodies(&ours, &json!([block("a", 2.0, 7.0), block("b", 2.1, 6.0), block("d", 1.0, 6.0)]));
        let starts =
            ["a: only here", "a: only in Fusion", "b: its volume", "b: its centre", "c is not in", "d is only in"];
        assert_eq!(found.len(), starts.len(), "{found:?}");
        assert!(found.iter().zip(starts).all(|(line, start)| line.starts_with(start)), "{found:?}");
    }

    /// What was not compared is not the same.
    #[test]
    fn a_body_needs_its_faces() {
        let (whole, bare) = (json!([body("a", 2.0, &[flat(6.0, [0.0; 3])])]), json!([body("a", 2.0, &[])]));
        let mut unsaid = bare.clone();
        unsaid[0].as_object_mut().unwrap().remove("each_face");
        for (ours, theirs) in [(&whole, &bare), (&bare, &whole), (&whole, &unsaid), (&bare, &bare), (&unsaid, &unsaid)]
        {
            let found = bodies(ours, theirs);
            assert!(found.iter().any(|line| line.contains("faces are not known")), "{found:?}");
        }
    }

    /// It has no volume to tell two of them apart by, and no mass.
    #[test]
    fn a_surface_is_held_to_its_side() {
        let sheet = |area: f64, up: f64| {
            let mut face = flat(area, [0.0; 3]);
            face["looks"] = json!([[0, 0, 0], [0, 0, up]]);
            json!([{ "body": "a", "solid": false, "volume": 0, "mass": 0, "centre": [0, 0, 0], "each_face": [face] }])
        };
        let ours = sheet(6.0, 1.0);
        assert_eq!(bodies(&ours, &ours), [""; 0]);
        for other in [sheet(6.0, -1.0), sheet(7.0, 1.0)] {
            assert_eq!(bodies(&ours, &other).len(), 2, "{:?}", bodies(&ours, &other));
        }
    }

    /// The wall of a hole through a tube, as rough as Fusion measures one.
    #[test]
    fn a_face_with_free_edges_is_held_to_its_surface() {
        let wall = |area: f64, x: f64, r: f64, free: bool| {
            let surface = json!({ "at": [x, 1, 0], "along": [0, 0, 1], "sizes": [r] });
            json!([body(
                "a",
                2.0,
                &[json!({ "kind": "Cylinder", "surface": surface, "area": area, "centre": [x, 1, 0.5], "free": free })]
            )])
        };
        let ours = wall(1.0, 2.0, 0.2, true);
        assert_eq!(bodies(&ours, &wall(1.04, 2.0, 0.2, true)), [""; 0]);
        assert_eq!(bodies(&ours, &wall(1.04, 2.0, 0.2, false)), [""; 0], "one side says so");
        for other in [wall(1.0, 2.00001, 0.2, true), wall(1.0, 2.0, 0.20001, true), wall(1.2, 2.0, 0.2, true)] {
            assert_eq!(bodies(&ours, &other).len(), 2);
        }
        assert_eq!(bodies(&wall(1.0, 2.0, 0.2, false), &wall(1.001, 2.0, 0.2, false)).len(), 2);
    }

    /// The groove whose middle Fusion has on the wrong side of the ring, at three heights.
    #[test]
    fn a_groove_round_a_bend_is_the_same_mirrored_in_its_ring() {
        let groove = |kind: &str, at: f64, z: f64| {
            let surface = json!({ "at": [3, 2, at], "along": [0, 0, 1], "sizes": [2, 0.5] });
            json!([body(
                "a",
                2.0,
                &[json!({ "kind": kind, "surface": surface, "area": 4.9348, "centre": [4.2, 0.8, z], "free": false })]
            )])
        };
        let middle = std::f64::consts::FRAC_1_PI;
        for (at, ours, theirs) in [(0.0, -middle, middle), (-0.2, -0.43117, 0.03117), (0.2, -0.1953, 0.5953)] {
            assert_eq!(bodies(&groove("Torus", at, ours), &groove("Torus", at, ours)), [""; 0]);
            assert_eq!(bodies(&groove("Torus", at, ours), &groove("Torus", at, theirs)), [""; 0]);
            assert_eq!(bodies(&groove("Torus", at, ours), &groove("Torus", at, theirs + 0.01)).len(), 2);
        }
        // Only a torus: two halves of a cylinder on either side of its middle are not the same.
        assert_eq!(bodies(&groove("Cylinder", 0.0, -0.3), &groove("Cylinder", 0.0, 0.3)).len(), 2);
    }

    /// The same twisted side as each program may give it: other parameters, and more of it than the face.
    #[test]
    fn a_free_form_face_is_held_to_where_it_lies() {
        let at = |u: f64, v: f64| [u * 4.0, v * u, v * 3.0];
        let points = |off: f64| -> Json {
            let steps = [0.1, 0.4, 0.7, 0.9];
            json!(steps.map(|u| steps.map(|v| [at(u, v)[0], at(u, v)[1] + off, at(u, v)[2]])).concat())
        };
        let part = |kind: &str, surface: Json| {
            let face =
                json!({ "kind": kind, "surface": surface, "area": 12.5, "centre": [2, 0.5, 1.5], "free": false });
            json!([body("a", 2.0, &[face])])
        };
        let ours = part(
            "Nurbs",
            json!({
                "points": points(0.0), "degree": [1, 1], "knots": [[0, 0, 1, 1], [0, 0, 1, 1]],
                "control": [at(0.0, 0.0), at(0.0, 1.0), at(1.0, 0.0), at(1.0, 1.0)],
            }),
        );
        let theirs = |off: f64| {
            let rows = [-0.5, 0.25, 1.0, 1.5].map(|u| [at(u, -0.2), at(u, 1.3)].map(|p| [p[0], p[1] + off, p[2]]));
            part(
                "Nurbs",
                json!({
                    "points": points(off), "degree": [2, 1], "knots": [[3, 3, 3, 5, 7, 7, 7], [0, 0, 1, 1]],
                    "control": rows.concat(), "weights": [1, 1, 1, 1, 1, 1, 1, 1],
                }),
            )
        };
        assert_eq!(bodies(&ours, &theirs(0.0)), [""; 0]);
        assert_eq!(bodies(&ours, &theirs(0.01)).len(), 2);
        // Fusion calls some of them a cone with an ellipse for a base, and tells only points.
        let cone = |off: f64| part("EllipticalCone", json!({ "points": points(off) }));
        assert_eq!(bodies(&ours, &cone(0.0)), [""; 0]);
        assert_eq!(bodies(&ours, &cone(0.01)).len(), 2);
        assert_eq!(bodies(&cone(0.0), &cone(0.0)).len(), 2, "points alone say nothing");
    }

    /// Taking the first or the nearest that fits would leave one of these over.
    #[test]
    fn faces_that_are_close_together_are_paired_soundly() {
        let row = |places: [f64; 3]| {
            let faces = places.map(|x| flat(1.0, [x * 1e-4, 0.0, 0.0]));
            json!({ "each_face": faces })
        };
        let (ours, theirs) = (row([1.0, 0.0, 2.0]), row([1.1, 2.2, 0.9]));
        let (ours, theirs) = (faces(&ours), faces(&theirs));
        for (a, b) in [(&ours, &theirs), (&theirs, &ours)] {
            let (here, there) = unmatched(a, b, &Widths::new());
            assert!(here.is_empty() && there.is_empty(), "{here:?} {there:?}");
        }
        let (here, there) = unmatched(&ours, &theirs[1..], &Widths::new());
        assert_eq!((here.len(), there.len()), (1, 0));
    }

    #[test]
    fn a_long_list_is_cut_short() {
        let mut many: Vec<Json> = (1..=9).map(|i| flat(f64::from(i), [0.0; 3])).collect();
        many[0]["kind"] = json!("EllipticalCylinder");
        let body = body("a", 1.0, &many);
        let line = told(faces(&body).iter().collect());
        assert!(line.starts_with("an EllipticalCylinder face of 100.0000 mm²") && line.ends_with(", 5 more"), "{line}");
    }
}
