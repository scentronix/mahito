// The curves of splines: as they are drawn, when a point moves, and with a tangent or a handle at an end.
const s = sketch(), c = s.sketchCurves, k = s.geometricConstraints, P = (p) => [p.x, p.y]
const fitted = (...at) => c.sketchFittedSplines.add(collection(at.map(([x, y]) => point(x, y, 0))))
const steered = (degree, ...at) => c.sketchControlPointSplines.add(at.map(([x, y]) => point(x, y, 0)), degree)
const seen = [], see = (e) => seen.push([[...e.geometry.controlPoints].map(P), e.length])
const hold = (...points) => { for (const p of points) p.isFixed = true }
const move = (p, x, y) => p.move(vector(x, y, 0))
see(fitted([0, 0], [3, 1])); see(fitted([0, 5], [2, 6], [5, 5])); see(steered(5, [0, 40], [1, 42], [3, 40], [4, 42], [5, 40], [7, 41], [8, 39]))
{ const round = fitted([0, 10], [4, 11], [5, 14], [1, 13]); round.isClosed = true; see(round); move(round.fitPoints.item(1), 1, -1); see(round) }
{ // a line at one end, then an arc at the other: both get the mean of how hard they pull
  const e = fitted([0, 20], [1, 22], [4, 21], [6, 23]), l = line(s, e.endSketchPoint, point(8, 23.5, 0))
  hold(l.startSketchPoint, l.endSketchPoint); k.addTangent(l, e); see(e)
  const a = turning(s, point(0, 19, 0), e.startSketchPoint, 1); hold(a.centerSketchPoint, a.startSketchPoint, a.endSketchPoint); k.addTangent(e, a); see(e)
  move(e.fitPoints.item(1), 0.4, -0.7); see(e)
}
{ // a handle that is turned and drawn out
  const e = fitted([0, 30], [1, 30], [1, 32]), h = e.activateTangentHandle(e.startSketchPoint)
  see(e); seen.push([P(h.startSketchPoint.geometry), P(h.endSketchPoint.geometry), h.isConstruction])
  move(h.endSketchPoint, 0.3, 0.9); see(e); move(e.fitPoints.item(2), 0.5, 0.5); see(e)
}
{ const e = steered(3, [0, 50], [1, 52], [3, 50], [4, 52], [4, 54]); see(e); move(e.controlPoints[1], 0.5, -1); see(e) }
return seen
