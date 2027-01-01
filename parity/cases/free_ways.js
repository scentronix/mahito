// Which way ellipses, arcs of them and splines run, seen from above: L or R for a round one, and where it starts for any
// that has ends. In the sketch, and at the low and the high edge of what is made of it; then for those of a body that
// were brought into another sketch, with its high or its low end, or one edge alone.
const drawn = (s) => s.sketchCurves.toArray().find((c) => !c.objectType.endsWith("Line"))
const way = (g, start) => [CURVE[g.curveType] === "NurbsCurve3D" ? "" : g.normal.z > 0 ? "L" : "R", start ? [start.geometry.x, start.geometry.y] : []]
const curve = (c) => way(c.geometry, closed(c.geometry) ? null : c.startSketchPoint)
const closed = (g) => ["Ellipse3D", "Circle3D"].includes(CURVE[g.curveType]), most = (s) => s.profiles.toArray().sort((a, b) => area(b) - area(a))[0]
const edge = (b, z) => b.edges.toArray().find((e) => !isLine(e) && Math.abs(e.pointOnEdge.z - z) < 1e-4)
const made = (s, h) => { const b = extrude(most(s), h).bodies.item(0); return [b, [curve(drawn(s)), ...[0, h].map((z) => { const e = edge(b, z); return way(e.geometry, closed(e.geometry) ? null : e.startVertex) })]] }
const whole = (a, b) => (s, x) => s.sketchCurves.sketchEllipses.add(point(x, 3, 0), point(x + a[0], 3 + a[1], 0), point(x + b[0], 3 + b[1], 0))
const shut = (s, c) => line(s, c.startSketchPoint, c.endSketchPoint)
const part = (u, v, from, by) => (s, x) => shut(s, s.sketchCurves.sketchEllipticalArcs.addByAngle(point(x, 3, 0), vector(...u, 0), vector(...v, 0), from, by))
const through = (all) => (s, x) => shut(s, s.sketchCurves.sketchFittedSplines.add(collection(all.map(([a, b]) => point(x + a, b, 0)))))
const wave = [[-2, 1], [-1, 2], [1, 2], [2, 1]]
const out = []; let x = 0
for (const [draw, all] of [
  [whole([2, 0], [0, 1]), true], [whole([2, 0], [0, -1]), true], [whole([1, 0], [0, 2]), true], [whole([1, 0], [0, -2])], [whole([1, 0], [0, 1])], [whole([1, 0], [0, -1])], [whole([0.8, 0.6], [-1.2, 1.6])],
  [part([2, 0], [0, 1], 0.3, 2.2), true], [part([2, 0], [0, 1], 2.5, -2.2)], [part([2, 0], [0, -1], 0.3, 2.2), true], [part([1, 0], [0, 2], 0.3, 2.2), true], [part([1, 0], [0, -2], 0.3, 2.2)], [part([1, 0], [0, -1], 0.3, 2.2)],
  [through(wave), true], [through([...wave].reverse()), true],
]) {
  const s = sketch(); draw(s, x += 6); const [b, first] = made(s, 1), row = [first]
  for (const [i, how] of (all ? ["high", "low", "edge", "foot"] : ["high"]).entries()) {
    const t = sketch(); if (how === "high" || how === "low") t.project(flat(b, "z", how === "high")); else { const c = t.project(edge(b, how === "edge" ? 1 : 0)).item(0); if (!closed(c.geometry)) shut(t, c) }
    row.push(made(t, 2 + i)[1]) // no two alike in the same place
  }
  out.push(row)
}
return out
