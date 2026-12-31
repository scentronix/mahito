// Which way a quarter turn goes about the chamfer round an end: of a rod drawn up or down, one that was revolved, and holes cut from above, from below and drilled. By one distance, by two, and by the same two the other way round.
const hole = (x, above) => { const b = box(x - 2, -2, x + 2, 2, "20 mm").bodies.item(0), s = sketch(flat(b, "z", above)), at = s.modelToSketchSpace(point(x, 0, 0)); circle(s, at.x, at.y, 1); extrude(smallest(s), "-20 mm", CUT); return b }
const drilled = (x) => {
  const b = box(x - 2, -2, x + 2, 2, "20 mm").bodies.item(0), s = sketch(flat(b, "z", true)), list = root.features.holeFeatures, i = list.createSimpleInput(value("20 mm"))
  i.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(x, 0, 2)))); i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); list.add(i); return b
}
const spun = (x) => {
  const s = sketch(XZ), at = [[0, 0], [0, 2], [1, 2], [1, 0]].map(([a, z]) => { const p = s.modelToSketchSpace(point(x + a, 0, z)); return point(p.x, p.y, 0) }), lines = at.map((p, i) => line(s, p, at[(i + 1) % 4]))
  const list = root.features.revolveFeatures, i = list.createInput(prof(s), lines[0], NEW); i.setAngleExtent(false, value("360 deg")); return list.add(i).bodies.item(0)
}
const makes = { up: (x) => rod(x, 0, 1, "20 mm").bodies.item(0), down: (x) => rod(x, 0, 1, "-20 mm").bodies.item(0), spun, above: (x) => hole(x, true), below: (x) => hole(x, false), drilled }
const out = {}; let x = 0
for (const [name, make] of Object.entries(makes)) for (const end of ["high", "low"]) for (const sizes of [["3 mm"], ["3 mm", "5 mm"], ["5 mm", "3 mm"]]) {
  const b = make(x), rims = b.edges.toArray().filter((e) => !isLine(e)).sort((e, f) => f.pointOnEdge.z - e.pointOnEdge.z), on = collection([rims.at(end === "high" ? 0 : -1)])
  const input = root.features.chamferFeatures.createInput2(), sets = input.chamferEdgeSets
  if (sizes.length === 1) sets.addEqualDistanceChamferEdgeSet(on, value(sizes[0]), false); else sets.addTwoDistancesChamferEdgeSet(on, value(sizes[0]), value(sizes[1]), false, false)
  root.features.chamferFeatures.add(input)
  const cone = b.faces.toArray().find((f) => f.geometry.surfaceType === C.SurfaceTypes.ConeSurfaceType), small = box(x + 6, 0, x + 7, 1, "3 mm").bodies.item(0)
  const list = root.features.circularPatternFeatures, turn = list.createInput(collection([small]), cone); turn.quantity = value("2"); turn.totalAngle = value("90 deg")
  const copy = list.add(turn).bodies.toArray().map((c) => c.boundingBox.minPoint.y).find((y) => Math.abs(y) > 5)
  ;(out[`${name}, ${end}`] ??= []).push([Math.round(cone.geometry.axis.z * 1e6) / 1e6 + 0, copy > 0 ? 1 : -1]); x += 20
}
return out
