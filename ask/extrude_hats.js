// On which side is a wall along open curves where the line from end to end touches or follows them on the way?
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
const h = Math.SQRT1_2
const shapes = {
  "hat": [[0, 0], [1, 0], [1, 1], [2, 1], [2, 0], [3, 0]], "hat down": [[0, 0], [1, 0], [1, -1], [2, -1], [2, 0], [3, 0]], "hat, upright": [[0, 0], [0, 1], [1, 1], [1, 2], [0, 2], [0, 3]], "hat, first brim": [[0, 0], [1, 0], [1, 1], [3, 1], [3, 0]], "hat, last brim": [[0, 0], [0, 1], [2, 1], [2, 0], [3, 0]],
  "hat, brim 0.01 lower": [[0, 0], [1, 0], [1, 1], [2, 1], [2, -0.01], [3, -0.01]], "hat, round": [[0, 0], [1, 0], [2, 0, [1.5, 0.5]], [3, 0]], "hat, slanted": [[0, 0], [1, 0], [1.5, 1], [2, 0], [3, 0]], "up and down": [[0, 0], [1, 0], [1, 1], [2, 1], [2, 0], [3, 0], [3, -2], [4, -2], [4, 0], [5, 0]],
  "M": [[0, 0], [1, 1], [2, 0], [3, 1], [4, 0]], "M, second higher": [[0, 0], [1, 1], [2, 0], [3, 2], [4, 0]], "M, 0.01 off": [[0, 0], [1, 1], [2, 0.01], [3, 1], [4, 0]], "M, 0.01 past": [[0, 0], [1, 1], [2, -0.01], [3, 1], [4, 0]],
  "N, second deeper": [[0, 0], [1, 1], [2, 0], [3, -2], [4, 0]], "N, straight through": [[0, 0], [1, 1], [3, -1], [5, 2], [6, 0]], "three steps": [[0, 0], [1, 0], [1, 1], [2, 1], [2, 2], [3, 2], [3, 3]], "three steps down": [[0, 3], [1, 3], [1, 2], [2, 2], [2, 1], [3, 1], [3, 0]], "steps, uneven": [[0, 0], [1, 0], [1, 1], [3, 1], [3, 3]],
  "two arcs up": [[0, 0], [2, 0, [1, 1]], [4, 0, [3, 1]]], "arcs, second larger": [[0, 0], [2, 0, [1, 1]], [6, 0, [4, -2]]], "touched by an arc": [[0, 0], [1, 2], [3, 2, [2, 0]], [4, 0]],
}
const out = {}
for (const [name, points] of Object.entries(shapes)) for (const back of [false, true]) out[`${name}${back ? ", drawn back" : ""}`] = get(() => wall(points, back))
return out
