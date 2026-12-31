//! Walls that lean: whether what they bound keeps its sides on the way up, and what they make where it does not.

use mahito_kernel::build::Curve;
use mahito_kernel::{Frame, Loop, Profile, Slab, V2};

use super::until::over;
use super::walls::bounded;
use super::{ModelError, Recipe, Result};

/// The lines and circles that an outline is on, as they were before it moved. Those of its corners are left out.
type Lines = Vec<[f64; 4]>;

fn line_of(curve: &Curve, by: f64) -> [f64; 4] {
    match *curve {
        Curve::Line { a, b } => {
            let d = (b - a).unit();
            [d.y, -d.x, a.x * d.y - a.y * d.x - by, 0.0]
        }
        Curve::Arc { c, r, sweep, .. } => [c.x, c.y, r * sweep.signum() - by, 1.0],
    }
}

/// Whether each of these is one of those too.
fn among(these: &Lines, those: &Lines) -> bool {
    let mut left = those.clone();
    these.iter().all(|a| {
        let same = |b: &[f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        left.iter().position(same).map(|i| left.swap_remove(i)).is_some()
    })
}

/// How far out three of these lines are when they meet in one point, for every three that do.
fn meetings(lines: &Lines) -> Vec<f64> {
    let mut out = Vec::new();
    for (i, [ax, ay, a, _]) in lines.iter().enumerate() {
        for [bx, by, b, _] in &lines[i + 1..] {
            let det = ax * by - ay * bx;
            if det.abs() < 1e-9 {
                continue;
            }
            let cross = |p: f64, q: f64| V2 { x: (p * by - q * ay) / det, y: (q * ax - p * bx) / det };
            let (at, way) = (cross(*a, *b), cross(1.0, 1.0));
            for [cx, cy, c, _] in lines {
                let slow = cx * way.x + cy * way.y - 1.0;
                if slow.abs() > 1e-9 {
                    out.push((c - cx * at.x - cy * at.y) / slow);
                }
            }
        }
    }
    out
}

/// What one side of a wall that leans sweeps, if that is something else than what it bounds at first. `edge` is
/// its outline so far out, also as seen from behind, and `by` how far out it is in the plane of the profile.
pub(super) fn lean(
    plane: &Frame,
    swept: &Recipe,
    by: f64,
    edge: &dyn Fn(f64, bool) -> Result<Vec<Loop<Curve>>>,
) -> Result<Option<Recipe>> {
    let refuse = || Err(ModelError::needs_fusion("A thin extrusion whose walls run into each other as they lean"));
    let (taper, flip) = match swept {
        Recipe::Prism { taper, plane: own, .. } => (*taper, own.z.dot(plane.z) < 0.0),
        Recipe::Between { taper, .. } => (*taper, false),
        // It is cut off somewhere below its end.
        Recipe::Upto { whole, .. } => return if lean(plane, whole, by, edge)?.is_some() { refuse() } else { Ok(None) },
        _ => return Ok(None),
    };
    let slope = taper.tan();
    if slope.abs() < 1e-12 {
        return Ok(None);
    }
    let edge = |z: f64| edge(by + z * slope, flip);
    let lines = |loops: &[Loop<Curve>], z: f64| -> Lines {
        loops.iter().flatten().map(|(curve, _)| line_of(curve, by + z * slope)).collect()
    };
    let sides = |z: f64| -> Result<Lines> { Ok(bounded(&edge(z)?)?.iter().flat_map(|area| lines(area, z)).collect()) };
    let (low, high) = match swept {
        Recipe::Prism { from, to, .. } => (*from, *to),
        // The further it leans out the higher it can come.
        Recipe::Between { base, top, .. } => {
            let (mut low, mut high) = (0.0, 0.0);
            for _ in 0..50 {
                let before: (f64, f64) = (low, high);
                for z in [low, high] {
                    for p in edge(z)?.iter().flatten().flat_map(|(c, _)| (0..=8).map(|i| c.at(f64::from(i) / 8.0))) {
                        for height in [over(plane, base, p), over(plane, top, p)] {
                            (low, high) = (height.min(low), height.max(high));
                        }
                    }
                }
                if low > before.0 - 1e-6 && high < before.1 + 1e-6 {
                    break;
                }
            }
            (low, high)
        }
        _ => return Ok(None),
    };
    let first = sides(0.0)?;
    let same = |a: &Lines, b: &Lines| a.len() == b.len() && among(a, b);
    let mut changed = false;
    for z in [low.min(0.0), high.max(0.0)] {
        changed |= z != 0.0 && !same(&first, &sides(z)?);
    }
    if !changed {
        return Ok(None);
    }
    let Recipe::Prism { plane, ends, .. } = swept else { return refuse() };
    let outline = lines(&edge(0.0)?, 0.0);
    if low.abs() > 1e-9 || outline.iter().any(|line| line[3] != 0.0) {
        return refuse();
    }
    let mut cuts: Vec<f64> = meetings(&outline).into_iter().map(|out| (out - by) / slope).collect();
    cuts.retain(|z| *z > 1e-7 && *z < high - 1e-7);
    cuts.extend([0.0, high]);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|b, a| *b - *a < 1e-7);
    let within = |i: usize| (cuts[i] + cuts[i + 1]) * 0.5;
    // Where one part ends and the next begins, found by halves: what has the same sides at both ends has them between.
    let mut parts = vec![0];
    let mut open = vec![(0, sides(within(0))?, cuts.len() - 2, sides(within(cuts.len() - 2))?)];
    if !same(&first, &open[0].1) || !same(&open[0].3, &sides(high)?) {
        return refuse();
    }
    while let Some((i, below, j, above)) = open.pop() {
        if same(&below, &above) {
            continue;
        }
        if !among(&below, &above) {
            // Fusion's own walls end before they close.
            return refuse();
        }
        if j == i + 1 {
            parts.push(j);
            continue;
        }
        let half = (i + j) / 2;
        let middle = sides(within(half))?;
        open.push((half, middle.clone(), j, above));
        open.push((i, below, half, middle));
    }
    let slab = |(k, from): (usize, &usize)| -> Result<Slab> {
        let (from, to) = (cuts[*from], parts.get(k + 1).map_or(high, |next| cuts[*next]));
        let areas = bounded(&edge((from + to) * 0.5)?)?.into_iter().map(Profile::of).collect();
        Ok(Slab { from, to, areas })
    };
    let slabs = parts.iter().enumerate().map(slab).collect::<Result<_>>()?;
    Ok(Some(Recipe::Opening { plane: *plane, slabs, slope, ends: ends.clone() }))
}
