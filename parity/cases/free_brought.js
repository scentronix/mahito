// Splines of a body in other sketches, as it is, turned over and back: an edge alone, which turns round with the body while
// its points stay, and a closed one with its face.
const P = (p) => { const g = p.worldGeometry; return [g.x, g.y, g.z] }, out = []
const wave = [[0, 2], [1, 3], [4, 2], [6, 3.5]], blob = [[1, 1], [3, 1.5], [3.5, 3.5], [1.2, 3]]
const spline = (s, all, x) => s.sketchCurves.sketchFittedSplines.add(collection(all.map(([a, b]) => point(a + x, b, 0))))
const open = (all) => (s, x) => { const c = spline(s, all, x), a = line(s, c.startSketchPoint, point(all[0][0] + x, 0, 0)), b = line(s, a.endSketchPoint, point(all.at(-1)[0] + x, 0, 0)); line(s, b.endSketchPoint, c.endSketchPoint) }
const up = (x, draw) => { const s = sketch(); draw(s, x); return extrude(prof(s), "10 mm") }
const turned = (e, look) => { const was = look(); e.extentOne.distance.expression = "-10 mm"; const down = look(); e.extentOne.distance.expression = "10 mm"; return [was, down, look()] }
let x = 0
for (const all of [wave, [...wave].reverse()]) for (const z of [0, 1]) {
  const e = up(x += 10, open(all)), b = e.bodies.item(0), t = sketch(), c = t.project(b.edges.toArray().find((e) => !isLine(e) && Math.abs(e.pointOnEdge.z - z) < 1e-4)).item(0)
  const on = line(t, c.startSketchPoint, point(x + 3, 9, 0))
  out.push(turned(e, () => [P(c.startSketchPoint), P(c.endSketchPoint), P(on.startSketchPoint), c.length]))
}
const e = up(x += 10, (s, x) => { spline(s, blob, x).isClosed = true }), t = sketch(); t.project(flat(e.bodies.item(0), "z", true))
const top = extrude(prof(t), "5 mm", NEW)
out.push(turned(e, () => [t.sketchCurves.item(0).length, t.profiles.count, measureBody(e.bodies.item(0)), measureBody(top.bodies.item(0))]))
return out
