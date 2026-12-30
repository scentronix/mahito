//! Whether two programs came to the same shapes.

use serde_json::Value as Json;

/// Fusion measures a body with free-form edges to about this part of its value.
const NEAR: f64 = 5e-4;

/// What differs between two lists of measured bodies, in words. Nothing if they are the same.
pub fn bodies(ours: &Json, theirs: &Json) -> Vec<String> {
    let list = |json: &Json| json.as_array().cloned().unwrap_or_default();
    let (ours, mut theirs) = (list(ours), list(theirs));
    let mut out = Vec::new();
    for body in &ours {
        let name = body["body"].as_str().unwrap_or_default();
        match theirs.iter().position(|other| other["body"] == body["body"]) {
            None => out.push(format!("{name} is not in Fusion's design.")),
            Some(i) => {
                let other = theirs.remove(i);
                for key in ["volume", "area", "centre", "min", "max", "faces", "edges"] {
                    if !same(&body[key], &other[key]) {
                        out.push(format!("{name}: its {key} is {} here and {} in Fusion.", body[key], other[key]));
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

fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));
            (a - b).abs() <= NEAR * a.abs().max(b.abs()).max(1.0)
        }
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Json::Object(a), Json::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k) == Some(v)),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn differences_are_told_by_name() {
        let body = |name: &str, volume: f64, planes: u32| json!({ "body": name, "volume": volume, "centre": [0.0, volume, 1e-9], "faces": { "Plane": planes } });
        let ours = json!([body("a", 2.0, 6), body("b", 2.0, 6), body("c", 2.0, 6)]);
        assert_eq!(bodies(&ours, &json!([body("c", 2.0005, 6), body("a", 2.0, 6), body("b", 2.0, 6)])), [""; 0]);
        let found = bodies(&ours, &json!([body("a", 2.0, 7), body("b", 2.1, 6), body("d", 1.0, 6)]));
        let starts = ["a: its faces", "b: its volume", "b: its centre", "c is not in", "d is only in"];
        assert_eq!(found.len(), starts.len(), "{found:?}");
        assert!(found.iter().zip(starts).all(|(line, start)| line.starts_with(start)), "{found:?}");
    }
}
