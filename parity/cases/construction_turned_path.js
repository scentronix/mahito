// A plane across a line, and one parallel to it, when the line turns: of the sketch across it x stays that of
// the plane. On each stands a pin of 0.1 x 2 mm at (0.3, 0.7) of its sketch.
const planes = root.constructionPlanes, s = sketch(), path = line(s, point(0, 0, 0), point(2, 0, 0)), seen = []
path.startSketchPoint.isFixed = true
// Its end goes by dimensions: what hangs on a point that is moved stays behind in Fusion until all is computed.
const far = s.sketchPoints.add(point(-10, -10, 0)), O = F.DimensionOrientations; far.isFixed = true
const [right, up] = [O.HorizontalDimensionOrientation, O.VerticalDimensionOrientation].map((way) => s.sketchDimensions.addDistanceDimension(far, path.endSketchPoint, way, point(-5, -5, 0)).parameter)
const plane = (kind, ...args) => { const i = planes.createInput(); i["setBy" + kind](...args); return planes.add(i) }
const pin = (on) => { const s = root.sketches.addWithoutEdges(on); circle(s, 0.3, 0.7, 0.1); extrude(prof(s), "2 mm") }
const across = plane("DistanceOnPath", path, value(0.5)); pin(across)
for (const [x, y] of [[2, 1], [1, 1], [2, 0]]) {
  seen.push(...measure()); up.expression = `${10 + y} cm`; right.expression = `${10 + x} cm`
}
// Parallel to one across an axis of the component the general rule counts.
for (const [k, [x, y]] of [[2, 0], [0, 2], [-2, 0]].entries()) {
  const own = line(sketch(), point(10 * k + 10, 0, 0), point(10 * k + 10 + x, y, 0)); pin(plane("Offset", plane("DistanceOnPath", own, value(0.5)), value("5 mm")))
}
return [...seen, ...measure()]
