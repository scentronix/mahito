// Which way the edges of walls along open curves run when these go down, both ways, or from or up to something.
// `top` has the edges at the upper end, `low` those at the lower one; an arc has the way it turns seen from above.
const all = root.features.extrudeFeatures, IN = F.ThinExtrudeWallLocation.Side1, MID = F.ThinExtrudeWallLocation.Center
const get = (f) => { try { return f() } catch (e) { return `! ${e.message.slice(0, 120)}` } }, n = (v) => Math.round(v * 100) / 100
let y = 0
const wall = (points, back, set) => {
  const s = sketch(), got = [], off = y, near = (c, [a, b]) => [c.startSketchPoint, c.endSketchPoint].find((p) => Math.hypot(p.geometry.x - a, p.geometry.y - b - off) < 1e-4); y += 12
  let last
  for (let i = 1; i < points.length; i++) {
    const [a, b, mid] = points[i], from = last ?? point(points[i - 1][0], points[i - 1][1] + off, 0), to = point(a, b + off, 0), [p, q] = back ? [to, from] : [from, to]
    const c = mid ? s.sketchCurves.sketchArcs.addByThreePoints(p, point(mid[0], mid[1] + off, 0), q) : line(s, p, q)
    got.push(c); last = near(c, [a, b])
  }
  const f = all.createInput(root.createOpenProfile(got.length === 1 ? got[0] : collection(got), false), NEW)
  set(f)
  const made = all.add(f), p = made.profile, b = made.bodies.item(0)
  const heights = [...new Set(b.vertices.toArray().map((v) => Math.round(v.geometry.z * 1e4) / 1e4))].sort((p, q) => p - q)
  const run = (z) => b.edges.toArray().map((e) => [e.startVertex.geometry, e.endVertex.geometry, e.geometry]).filter(([a, c]) => Math.abs(a.z - z) < 1e-4 && Math.abs(c.z - z) < 1e-4).map(([a, c, g]) => `${n(a.x)},${n(a.y - off)}>${n(c.x)},${n(c.y - off)}${g.objectType.includes("Arc") ? (g.normal.z > 0 ? " left" : " right") : ""}`).sort()
  return Object.fromEntries(heights.map((z) => [z, run(z)]))
}
const dist = (x) => F.DistanceExtentDefinition.create(value(x)), X = F.ExtentDirections, UP = X.PositiveExtentDirection, DOWN = X.NegativeExtentDirection
const plane = (z) => { const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value(z)); return root.constructionPlanes.add(i) }
const ways = {
  down: (i) => { i.setOneSideExtent(dist("10 mm"), DOWN); i.setThinExtrude(IN, value("1 mm")) }, below: (i) => { i.setDistanceExtent(false, value("-10 mm")); i.setThinExtrude(IN, value("1 mm")) },
  "down, centre": (i) => { i.setOneSideExtent(dist("10 mm"), DOWN); i.setThinExtrude(MID, value("1 mm")) }, "up, outside": (i) => { i.setOneSideExtent(dist("10 mm"), UP); i.setThinExtrude(F.ThinExtrudeWallLocation.Side2, value("1 mm")) },
  symmetric: (i) => { i.setSymmetricExtent(value("10 mm"), false); i.setThinExtrude(IN, value("1 mm")) }, "symmetric, centre": (i) => { i.setSymmetricExtent(value("10 mm"), false); i.setThinExtrude(MID, value("1 mm")) },
  "two sides": (i) => { i.setTwoSidesExtent(dist("10 mm"), dist("5 mm")); i.setThinExtrude(IN, value("1 mm"), IN, value("1 mm")) }, offset: (i) => { i.startExtent = F.OffsetStartDefinition.create(value("5 mm")); i.setDistanceExtent(false, value("10 mm")); i.setThinExtrude(IN, value("1 mm")) },
  "up to a plane": (i) => { i.setOneSideExtent(F.ToEntityExtentDefinition.create(plane("20 mm"), false), UP); i.setThinExtrude(IN, value("1 mm")) },
}
const shapes = { left: [[0, 0], [2, 0], [2, 2]], right: [[0, 0], [2, 0], [2, -2]], "lines and arc": [[0, 0], [2, 0], [3, -1, [2 + Math.SQRT1_2, -1 + Math.SQRT1_2]], [3, -3]], "arcs each way": [[0, 0], [2, 0, [1, 1]], [5, 0, [3.5, -1.5]]], line: [[0, 0], [2, 0]], arc: [[1, 0], [0, 1, [Math.SQRT1_2, Math.SQRT1_2]]] }
const out = {}
for (const [name, points] of Object.entries(shapes)) for (const [how, set] of Object.entries(ways)) for (const back of [false, true]) out[`${name}, ${how}${back ? ", drawn back" : ""}`] = get(() => wall(points, back, set))
// Lines in one line, drawn and picked in another order than they follow on each other.
const straight = (at, drawn, picked) => {
  const s = sketch(), got = []; y += 3
  for (const i of drawn) got[i] = line(s, point(at[i][0], y, 0), point(at[i][1], y, 0))
  const end = (x) => got.flatMap((l) => [l.startSketchPoint, l.endSketchPoint]).filter((p) => Math.abs(p.geometry.x - x) < 1e-6)
  const [p, q] = end(1); p.merge(q)
  const f = all.createInput(root.createOpenProfile(collection(picked.map((i) => got[i])), false), NEW); ways["up, outside"](f)
  return all.add(f).bodies.item(0).edges.toArray().map((e) => [e.startVertex.geometry, e.endVertex.geometry]).filter(([a, c]) => Math.abs(a.z - c.z) < 1e-6 && Math.abs(a.x - c.x) > 0.5).map(([a, c]) => `${a.z}: ${n(a.x)}>${n(c.x)}`).sort()
}
for (const [name, at] of Object.entries({ along: [[0, 1], [1, 2]], against: [[1, 0], [2, 1]], apart: [[1, 0], [1, 2]], together: [[0, 1], [2, 1]] })) for (const drawn of [[0, 1], [1, 0]]) for (const picked of [[0, 1], [1, 0]]) out[`straight, ${name}, drawn ${drawn}, picked ${picked}`] = get(() => straight(at, drawn, picked))
return out
