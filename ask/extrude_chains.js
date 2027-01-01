// Which way the edges of a wall along open curves run, by the order the curves were picked in and the way they were
// drawn, and how far a chain goes. `top` has the edges at the upper end, each from where to where; `path` the curves.
const all = root.features.extrudeFeatures, IN = F.ThinExtrudeWallLocation.Side1, MID = F.ThinExtrudeWallLocation.Center
const get = (f) => { try { return f() } catch (e) { return `! ${e.message.slice(0, 120)}` } }, n = (v) => Math.round(v * 100) / 100
let y = 0
const wall = (points, picked, { back = [], shared = true, chain = false, place = IN, order } = {}) => {
  const s = sketch(), at = points.map(([a, b]) => point(a, b + y, 0)), got = [], off = y; y += 6
  for (const i of order ?? points.slice(1).map((_, i) => i)) got[i] = back.includes(i) ? line(s, at[i + 1], at[i]) : line(s, at[i], at[i + 1])
  const end = (i) => (back.includes(i) ? got[i].startSketchPoint : got[i].endSketchPoint), start = (i) => (back.includes(i) ? got[i].endSketchPoint : got[i].startSketchPoint)
  for (let i = 0; i + 1 < got.length; i++) shared ? end(i).merge(start(i + 1)) : s.geometricConstraints.addCoincident(end(i), start(i + 1))
  const f = all.createInput(root.createOpenProfile(picked.length === 1 ? got[picked[0]] : collection(picked.map((i) => got[i])), chain), NEW)
  f.setDistanceExtent(false, value("10 mm")); f.setThinExtrude(place, value("1 mm"))
  const made = all.add(f), p = made.profile, lines = s.sketchCurves.toArray(), b = made.bodies.item(0)
  const run = (z) => b.edges.toArray().map((e) => [e.startVertex.geometry, e.endVertex.geometry]).filter(([a, c]) => Math.abs(a.z - z) < 1e-6 && Math.abs(c.z - z) < 1e-6).map(([a, c]) => `${n(a.x)},${n(a.y - off)}>${n(c.x)},${n(c.y - off)}`).sort()
  return { path: get(() => Array.from({ length: p.count }, (_, i) => got.findIndex((l) => l.equals(p.item(i).entity)))), volume: n(b.volume), top: run(1), low: run(0) }
}
const ell = [[0, 0], [2, 0], [2, 2]], ess = [[0, 0], [2, 0], [2, 2], [4, 2]], out = {}
const cases = {
  "line": [[[0, 0], [2, 0]], [0]], "corner": [ell, [0, 1]], "corner, picked back": [ell, [1, 0]], "corner, drawn back": [ell, [0, 1], { back: [0, 1] }], "corner, both": [ell, [1, 0], { back: [0, 1] }],
  "corner, first turned": [ell, [0, 1], { back: [0] }], "corner, second turned": [ell, [0, 1], { back: [1] }], "corner, second first": [ell, [0, 1], { order: [1, 0] }], "corner, second first, picked back": [ell, [1, 0], { order: [1, 0] }],
  "corner, first turned, picked back": [ell, [1, 0], { back: [0] }], "corner, second turned, picked back": [ell, [1, 0], { back: [1] }],
  "ess": [ess, [0, 1, 2]], "ess, picked back": [ess, [2, 1, 0]], "ess, from the middle": [ess, [1, 2, 0]], "ess, middle and back": [ess, [1, 0, 2]], "ess, middle turned": [ess, [0, 1, 2], { back: [1] }], "ess, drawn back": [ess, [0, 1, 2], { back: [0, 1, 2] }],
  "ess, centre, picked back": [ess, [2, 1, 0], { place: MID }], "ess, drawn from the end": [ess, [0, 1, 2], { order: [2, 1, 0] }],
  "chain": [ess, [0], { chain: true }], "chain from the middle": [ess, [1], { chain: true }], "chain from the end": [ess, [2], { chain: true }], "chain, drawn back": [ess, [0], { chain: true, back: [0, 1, 2] }], "chain of points that coincide": [ess, [0], { chain: true, shared: false }],
  "points that coincide": [ess, [0, 1, 2], { shared: false }],
}
for (const [name, args] of Object.entries(cases)) out[name] = get(() => wall(...args))
return out
