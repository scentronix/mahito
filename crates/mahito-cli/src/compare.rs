//! Whether two programs came to the same shapes.

use mahito_kernel::{Surface, V3};
use serde_json::Value as Json;

/// Fusion measures a body with free-form edges to about this part of its value.
const NEAR: f64 = 5e-4;
/// The most faces listed for a body on each side.
const LISTED: usize = 4;

/// What a body is compared by besides its faces.
const MEASURES: [&str; 5] = ["volume", "area", "centre", "min", "max"];

/// Whether two bodies measured with `each_face` are the same shape in the same place.
pub fn same_body(a: &Json, b: &Json) -> bool {
    let (p, q) = (faces(a), faces(b));
    let (alone, others) = unmatched(&p, &q);
    MEASURES.iter().all(|key| same(&a[key], &b[key])) && !p.is_empty() && alone.is_empty() && others.is_empty()
}

/// The faces that only one of two bodies has, in words, for each of the two.
pub fn alone(a: &Json, b: &Json) -> [Option<String>; 2] {
    let (p, q) = (faces(a), faces(b));
    let (here, there) = unmatched(&p, &q);
    [here, there].map(|faces| (!faces.is_empty()).then(|| told(faces)))
}

/// What differs between two lists of bodies measured with `each_face`, in words. Nothing if they
/// are the same.
///
/// Edges are left out: Fusion divides some where they cross the seam of a cylinder or a torus, so
/// their number can differ for the same shape.
pub fn bodies(ours: &Json, theirs: &Json) -> Vec<String> {
    // A cut that takes all of a body away leaves an empty one in Fusion.
    let empty = |body: &Json| body["volume"].as_f64() == Some(0.0) && body["each_face"] == Json::Array(Vec::new());
    let list = |json: &Json| -> Vec<Json> {
        json.as_array().into_iter().flatten().filter(|body| !empty(body)).cloned().collect()
    };
    let (ours, mut theirs) = (list(ours), list(theirs));
    let mut out = Vec::new();
    for body in &ours {
        let name = body["body"].as_str().unwrap_or_default();
        match theirs.iter().position(|other| other["body"] == body["body"]) {
            None => out.push(format!("{name} is not in Fusion's design.")),
            Some(i) => {
                let other = theirs.remove(i);
                for key in MEASURES {
                    if !same(&body[key], &other[key]) {
                        out.push(format!("{name}: its {key} is {} here and {} in Fusion.", body[key], other[key]));
                    }
                }
                let (here, there) = (faces(body), faces(&other));
                for (faces, place) in [(&here, "here"), (&there, "in Fusion")] {
                    if faces.is_empty() {
                        out.push(format!("{name}: its faces are not known {place}, so they were not compared."));
                    }
                }
                if here.is_empty() || there.is_empty() {
                    continue;
                }
                let (here, there) = unmatched(&here, &there);
                for (alone, place) in [(here, "here"), (there, "in Fusion")] {
                    if !alone.is_empty() {
                        out.push(format!("{name}: only {place} it has {}.", told(alone)));
                    }
                }
            }
        }
    }
    out.extend(
        theirs.iter().map(|b| format!("{} is only in Fusion's design.", b["body"].as_str().unwrap_or_default())),
    );
    out
}

#[derive(Debug)]
struct Face<'a> {
    kind: &'a str,
    /// None for one Mahito has no such surface for.
    surface: Option<Surface>,
    area: f64,
    centre: V3,
    /// Whether it has an edge that is no line, circle or ellipse.
    free: bool,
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
        let (area, centre) = (face["area"].as_f64().unwrap_or(f64::NAN), point(&face["centre"]).unwrap_or(nan));
        Face { kind, surface, area, centre, free: face["free"] != false }
    };
    body["each_face"].as_array().into_iter().flatten().map(read).collect()
}

/// Where the surface lies is exact in both programs. How far the face reaches on it is not in
/// Fusion, for one with a free-form edge: up to 6 % of its area, and the centre 6 % of its size, or
/// more for a face of a hundredth of a millimetre. The others are off by 1 in 70 000 at most.
fn same_face(a: &Face, b: &Face) -> bool {
    let (part, reach) = if a.free || b.free { (0.1, 5e-4) } else { (1e-4, 1e-6) };
    let area = a.area.max(b.area);
    let near = |centre: V3| centre.dist(b.centre) <= part * area.sqrt() + reach;
    a.surface.zip(b.surface).is_some_and(|(a, b)| a.same(&b).is_some())
        && (a.area - b.area).abs() <= part * area + 1e-9
        && (near(a.centre) || in_ring(a).is_some_and(near))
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
fn unmatched<'a>(ours: &'a [Face<'a>], theirs: &'a [Face<'a>]) -> (Vec<&'a Face<'a>>, Vec<&'a Face<'a>>) {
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
        ours.iter().map(|a| (0..theirs.len()).filter(|&j| same_face(a, &theirs[j])).collect()).collect();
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

fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));
            (a - b).abs() <= NEAR * a.abs().max(b.abs()).max(1.0)
        }
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn flat(area: f64, centre: [f64; 3]) -> Json {
        let surface = json!({ "at": centre, "along": [0, 0, 1], "sizes": [] });
        json!({ "kind": "Plane", "surface": surface, "area": area, "centre": centre, "free": false })
    }

    fn body(name: &str, volume: f64, faces: &[Json]) -> Json {
        json!({ "body": name, "volume": volume, "centre": [0.0, volume, 1e-9], "each_face": faces })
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
            let (here, there) = unmatched(a, b);
            assert!(here.is_empty() && there.is_empty(), "{here:?} {there:?}");
        }
        let (here, there) = unmatched(&ours, &theirs[1..]);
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
