//! The plain surface that a surface of another kind turns out to be: a plane, cylinder, cone, sphere or torus.

use crate::math::{V3, v3};
use crate::nurbs::Nurbs;
use crate::solid::Result;
use crate::surface::Surface;

/// How far a surface may be from the plain one it is taken for, in centimetres.
const SAME: f64 = 1e-6;

/// Points with how a surface goes on from there both ways, as points with normals. Where a side has
/// shrunk to a point there is none.
pub fn normals(samples: Vec<(V3, V3, V3)>) -> Vec<(V3, V3)> {
    let longest = |of: fn(&(V3, V3, V3)) -> V3| samples.iter().map(|s| of(s).len()).fold(0.0, f64::max) * 1e-9;
    let (u, v) = (longest(|s| s.1), longest(|s| s.2));
    let normal = |du: V3, dv: V3| if du.len() > u && dv.len() > v { du.unit().cross(dv.unit()) } else { V3::ZERO };
    samples.iter().map(|(p, du, dv)| (*p, normal(*du, *dv))).collect()
}

/// The plain surface that points and normals all over a surface lie on, and whether its normal agrees
/// with theirs. Exactly, or not at all.
pub fn plain(samples: &[(V3, V3)]) -> Option<(Surface, bool)> {
    let clear: Vec<(V3, V3)> = samples.iter().filter(|(_, n)| n.len() > 1e-6).map(|(p, n)| (*p, n.unit())).collect();
    let (first, normal) = *clear.first()?;
    let middle = clear.iter().fold(V3::ZERO, |s, (p, _)| s + *p) * (1.0 / clear.len() as f64);
    let size = samples.iter().map(|(p, _)| p.dist(middle)).fold(0.0, f64::max);
    if !(size > SAME && size < 1e7) {
        return None;
    }
    // Everything about its middle and of size 1, so that no equation weighs more than another.
    let near: Vec<(V3, V3)> = clear.iter().map(|(p, n)| ((*p - middle) * (1.0 / size), *n)).collect();
    let out = |p: V3| middle + p * size;
    let holds = |s: Surface| {
        let agree = s.normal(first).dot(normal) > 0.0;
        let sign = if agree { 1.0 } else { -1.0 };
        let on = samples.iter().all(|(p, _)| s.dist(*p).abs() < SAME);
        (on && clear.iter().all(|(p, n)| s.normal(*p).dot(*n) * sign > 0.999_999)).then_some((s, agree))
    };
    let plane = Surface::Plane { o: first, n: normal };
    if let Some(found) = holds(plane) {
        return Some(found);
    }
    // Every normal goes through the centre: p = o + n r.
    let rows = near.iter().flat_map(|(p, n)| [V3::X, V3::Y, V3::Z].map(|e| (vec![e.x, e.y, e.z, n.dot(e)], p.dot(e))));
    if let Some(found) =
        solved(rows, 4).and_then(|x| holds(Surface::Sphere { o: out(v3(x[0], x[1], x[2])), r: x[3].abs() * size }))
    {
        return Some(found);
    }
    // The normals of a cylinder and of a cone lean alike to the axis.
    let mean = near.iter().fold(V3::ZERO, |s, (_, n)| s + *n) * (1.0 / near.len() as f64);
    let axis = least(near.iter().map(|(_, n)| (*n - mean).array().to_vec()), 3);
    let axis = v3(axis[0], axis[1], axis[2]);
    let lean = mean.dot(axis);
    if lean.abs() < 1e-7 {
        let (x, y) = (axis.any_perpendicular(), axis.cross(axis.any_perpendicular()));
        let rows = near.iter().flat_map(|(p, n)| [x, y].map(|e| (vec![x.dot(e), y.dot(e), n.dot(e)], p.dot(e))));
        let found =
            solved(rows, 3).map(|c| Surface::Cylinder { o: out(x * c[0] + y * c[1]), axis, r: c[2].abs() * size });
        if let Some(found) = found.and_then(holds) {
            return Some(found);
        }
    } else if let Some(x) = solved(near.iter().map(|(p, n)| (n.array().to_vec(), n.dot(*p))), 3) {
        let o = out(v3(x[0], x[1], x[2]));
        let axis = if (first - o).dot(axis) < 0.0 { -axis } else { axis };
        let half = lean.abs().min(1.0).asin();
        if half < std::f64::consts::FRAC_PI_2 - 1e-6
            && let Some(found) = holds(Surface::Cone { o, axis, half })
        {
            return Some(found);
        }
    }
    // Every normal of a torus crosses its axis: a line d through o with n · (o × d) + d · (p × n) = 0.
    let line = least(near.iter().map(|(p, n)| [n.array(), p.cross(*n).array()].concat()), 6);
    let (moment, d) = (v3(line[0], line[1], line[2]), v3(line[3], line[4], line[5]));
    if d.len() < 1e-3 {
        return None;
    }
    let o = d.cross(moment) * (1.0 / d.dot(d));
    let axis = d.unit();
    // In the plane of height and distance from the axis it is a circle: c = p - n r.
    let rows = near.iter().flat_map(|(p, n)| {
        let h = (*p - o).dot(axis);
        let away = *p - o - axis * h;
        let way = away.unit();
        [(vec![1.0, 0.0, n.dot(axis)], h), (vec![0.0, 1.0, n.dot(way)], away.len())]
    });
    let x = solved(rows, 3)?;
    let torus = Surface::Torus { o: out(o + axis * x[0]), axis, major: x[1] * size, minor: x[2].abs() * size };
    if x[1] > 0.0 { holds(torus) } else { None }
}

/// The unit vector that the rows are nearest to being at right angles to.
fn least(rows: impl Iterator<Item = Vec<f64>>, n: usize) -> Vec<f64> {
    let mut a = vec![vec![0.0; n]; n];
    for row in rows {
        for i in 0..n {
            for j in 0..n {
                a[i][j] += row[i] * row[j];
            }
        }
    }
    // Jacobi: turn two axes at a time until nothing is left beside the diagonal.
    let mut v: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| f64::from(u8::from(i == j))).collect()).collect();
    for _ in 0..60 {
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
                let (s, c) = theta.sin_cos();
                for row in a.iter_mut().chain(v.iter_mut()) {
                    (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
                }
                for k in 0..n {
                    (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
                }
            }
        }
    }
    let i = (0..n).min_by(|&i, &j| a[i][i].total_cmp(&a[j][j])).unwrap_or(0);
    v.iter().map(|row| row[i]).collect()
}

/// The least squares solution of rows of `n` factors with what each comes to. None if they do not tell.
fn solved(rows: impl Iterator<Item = (Vec<f64>, f64)>, n: usize) -> Option<Vec<f64>> {
    let mut a = vec![vec![0.0; n + 1]; n];
    for (row, value) in rows {
        for i in 0..n {
            for j in 0..n {
                a[i][j] += row[i] * row[j];
            }
            a[i][n] += row[i] * value;
        }
    }
    for i in 0..n {
        let best = (i..n).max_by(|&p, &q| a[p][i].abs().total_cmp(&a[q][i].abs()))?;
        a.swap(i, best);
        if a[i][i].abs() < 1e-14 {
            return None;
        }
        for k in 0..n {
            if k != i {
                let factor = a[k][i] / a[i][i];
                for j in i..=n {
                    a[k][j] -= factor * a[i][j];
                }
            }
        }
    }
    Some((0..n).map(|i| a[i][n] / a[i][i]).collect())
}

/// The plain surface that a B-spline surface is, and whether their normals agree. It is given as for [`Nurbs::new`].
pub fn spline(
    degree: [usize; 2],
    knots: [Vec<f64>; 2],
    points: Vec<V3>,
    weights: Vec<f64>,
) -> Result<Option<(Surface, bool)>> {
    // More places in each stretch between knots than its polynomial has room to bend between.
    let looks = |i: usize| degree[i].saturating_mul(2).saturating_add(1);
    let size = |i: usize| {
        let stretches = knots[i].windows(2).filter(|w| w[0] < w[1]).count();
        stretches.saturating_mul(looks(i)).saturating_mul(degree[i].saturating_add(1))
    };
    // One that needs so many pieces is none of the plain ones.
    if size(0).saturating_mul(size(1)) > 20_000_000 {
        return Ok(None);
    }
    let net = Nurbs::new(degree, knots, points, weights)?;
    let [us, vs] = [0, 1].map(|i| {
        let n = looks(i);
        let within = |(a, b): &(f64, f64)| (0..n).map(|j| a + (b - a) * j as f64 / n as f64).collect::<Vec<_>>();
        net.spans(i).iter().flat_map(within).chain([net.range(i).1]).collect::<Vec<_>>()
    });
    let samples = vs.iter().flat_map(|v| us.iter().map(|u| net.at(*u, *v))).map(|spot| (spot.p, spot.du, spot.dv));
    Ok(plain(&normals(samples.collect())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEZIER: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

    /// A quarter circle as a rational curve of degree 2, about the origin.
    fn quarter(r: f64) -> [(V3, f64); 3] {
        [(v3(r, 0.0, 0.0), 1.0), (v3(r, r, 0.0), 0.5f64.sqrt()), (v3(0.0, r, 0.0), 1.0)]
    }

    fn found(degree: usize, knots: &[f64], points: Vec<(V3, f64)>) -> Option<(Surface, bool)> {
        let (points, weights) = points.into_iter().unzip();
        spline([degree, 2], [knots.into(), BEZIER.into()], points, weights).unwrap()
    }

    /// A quarter circle at the first radius and height, and at the second.
    fn rows(rows: [(f64, f64); 2]) -> Vec<(V3, f64)> {
        rows.iter().flat_map(|(r, z)| quarter(*r).map(|(p, w)| (p + V3::Z * *z, w))).collect()
    }

    /// The surface that is swept from the one to the other.
    fn swept(ends: [(f64, f64); 2]) -> Option<(Surface, bool)> {
        found(1, &[0.0, 0.0, 1.0, 1.0], rows(ends))
    }

    #[test]
    fn a_spline_that_is_a_plain_surface_is_known() {
        let (cylinder, agrees) = swept([(2.0, 0.0), (2.0, 3.0)]).unwrap();
        assert!(cylinder.same(&Surface::Cylinder { o: V3::ZERO, axis: V3::Z, r: 2.0 }).is_some(), "{cylinder:?}");
        assert!(!agrees); // up cross round points in
        let (cone, _) = swept([(2.0, 0.0), (1.0, 3.0)]).unwrap();
        let half = (1.0f64 / 3.0).atan();
        assert!(cone.same(&Surface::Cone { o: V3::Z * 6.0, axis: -V3::Z, half }).is_some(), "{cone:?}");
        assert!(matches!(swept([(2.0, 1.0), (1.0, 1.0)]), Some((Surface::Plane { .. }, _))));
        // A quarter of a tube round a quarter of an axis, and an eighth of a sphere.
        for (major, minor) in [(3.0, 0.5), (0.0, 2.0)] {
            let way = quarter(1.0);
            let row = |(q, w): (V3, f64)| way.map(|(d, k)| (d * (major + q.x) + V3::Z * q.y, w * k));
            let points = quarter(minor).into_iter().flat_map(row).collect();
            let (found, _) = found(2, &BEZIER, points).unwrap();
            let wanted = match major {
                0.0 => Surface::Sphere { o: V3::ZERO, r: 2.0 },
                _ => Surface::Torus { o: V3::ZERO, axis: V3::Z, major, minor },
            };
            assert!(found.same(&wanted).is_some(), "{found:?}");
        }
    }

    #[test]
    fn one_that_is_not_quite_a_plain_surface_is_not_taken_for_one() {
        let mut bent = rows([(2.0, 0.0), (2.0, 3.0)]);
        bent[1].0.x += 1e-5;
        assert!(found(1, &[0.0, 0.0, 1.0, 1.0], bent).is_none());
    }
}
