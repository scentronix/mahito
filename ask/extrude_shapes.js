// What makes the edges at the upper end of a wall along open curves go the way they do? Each shape drawn to and fro.
// `top` has the edges at the upper end, `low` those at the lower one; an arc has the way it turns seen from above.
const all = root.features.extrudeFeatures, IN = F.ThinExtrudeWallLocation.Side1, MID = F.ThinExtrudeWallLocation.Center
const get = (f) => { try { return f() } catch (e) { return `! ${e.message.slice(0, 120)}` } }, n = (v) => Math.round(v * 100) / 100
let y = 0
const wall = (points, back, place = IN) => {
  const s = sketch(), got = [], off = y, near = (c, [a, b]) => [c.startSketchPoint, c.endSketchPoint].find((p) => Math.hypot(p.geometry.x - a, p.geometry.y - b - off) < 1e-4); y += 12
  let last
  for (let i = 1; i < points.length; i++) {
    const [a, b, mid] = points[i], from = last ?? point(points[i - 1][0], points[i - 1][1] + off, 0), to = point(a, b + off, 0), [p, q] = back ? [to, from] : [from, to]
    const c = mid ? s.sketchCurves.sketchArcs.addByThreePoints(p, point(mid[0], mid[1] + off, 0), q) : line(s, p, q)
    got.push(c); last = near(c, [a, b])
  }
  const f = all.createInput(root.createOpenProfile(got.length === 1 ? got[0] : collection(got), false), NEW)
  f.setDistanceExtent(false, value("10 mm")); f.setThinExtrude(place, value("1 mm"))
  const made = all.add(f), p = made.profile, b = made.bodies.item(0)
  const run = (z) => b.edges.toArray().map((e) => [e.startVertex.geometry, e.endVertex.geometry, e.geometry]).filter(([a, c]) => Math.abs(a.z - z) < 1e-6 && Math.abs(c.z - z) < 1e-6).map(([a, c, g]) => `${n(a.x)},${n(a.y - off)}>${n(c.x)},${n(c.y - off)}${g.objectType.includes("Arc") ? (g.normal.z > 0 ? " left" : " right") : ""}`).sort()
  return { path: get(() => Array.from({ length: p.count }, (_, i) => got.findIndex((l) => l.equals(p.item(i).entity)))), top: run(1), low: run(0) }
}
const shapes = {
  "line along x": [[0, 0], [2, 0]], "line against x": [[2, 0], [0, 0]], "line along y": [[0, 0], [0, 2]], "two in a line": [[0, 0], [1, 0], [2, 0]], "two in a line, against x": [[2, 0], [1, 0], [0, 0]],
  "left": [[0, 0], [2, 0], [2, 2]], "right": [[0, 0], [2, 0], [2, -2]], "left, from above": [[0, 2], [0, 0], [2, 0]], "right, upwards": [[0, 0], [0, 2], [2, 2]], "left, backwards": [[2, 2], [0, 2], [0, 0]], "right, backwards": [[2, 0], [0, 0], [0, 2]], "left, away": [[-5, -4], [-3, -4], [-3, -2]], "blunt right": [[0, 0], [3, 1], [6, 0]],
  "S": [[0, 0], [2, 0], [2, 2], [4, 2]], "S, mirrored": [[0, 2], [2, 2], [2, 0], [4, 0]], "S, from the right": [[4, 2], [2, 2], [2, 0], [0, 0]], "S, upright": [[0, 0], [0, 2], [2, 2], [2, 4]], "S, upright mirrored": [[2, 0], [2, 2], [0, 2], [0, 4]], "S, away": [[-7, -5], [-5, -5], [-5, -3], [-3, -3]],
  "S, longer first": [[0, 0], [3, 0], [3, 2], [4, 2]], "S, longer last": [[0, 0], [1, 0], [1, 2], [4, 2]], "S, mirrored, longer first": [[0, 2], [3, 2], [3, 0], [4, 0]], "S, mirrored, longer last": [[0, 2], [1, 2], [1, 0], [4, 0]],
  "U": [[0, 2], [0, 0], [3, 0], [3, 2]], "U upside down": [[0, 0], [0, 2], [3, 2], [3, 0]], "hook": [[0, 0], [4, 0], [4, 2], [3, 2], [3, 1]], "steps": [[0, 0], [1, 0], [1, 1], [2, 1], [2, 2]], "steps down": [[0, 2], [1, 2], [1, 1], [2, 1], [2, 0]],
  "arc to the left": [[1, 0], [0, 1, [Math.SQRT1_2, Math.SQRT1_2]]], "arc to the right": [[0, 1], [1, 0, [Math.SQRT1_2, Math.SQRT1_2]]], "line and arc left": [[0, 0], [2, 0], [3, 1, [2 + Math.SQRT1_2, 1 - Math.SQRT1_2]]], "line and arc right": [[0, 0], [2, 0], [3, -1, [2 + Math.SQRT1_2, -1 + Math.SQRT1_2]]], "two arcs": [[0, 0], [2, 0, [1, 1]], [4, 0, [3, -1]]], "arc between lines": [[0, 0], [2, 0], [3, 1, [2 + Math.SQRT1_2, 1 - Math.SQRT1_2]], [3, 3]],
}
const out = {}
for (const [name, points] of Object.entries(shapes)) for (const back of [false, true]) out[`${name}${back ? ", drawn back" : ""}`] = get(() => wall(points, back))
for (const name of ["left", "right", "S", "two arcs"]) out[`${name}, centre`] = get(() => wall(shapes[name], false, MID))
return out
