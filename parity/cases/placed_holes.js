// Holes that no sketch has a point for: by their distance to one or two edges, in the centre of a round
// edge, on an edge and at a corner. Each keeps to what holds it while the plate changes.
const holes = root.features.holeFeatures, P = (name, says) => design.userParameters.add(name, value(says), "mm", "")
const wide = P("wide", "60 mm"), deep = P("deep", "40 mm"), off = P("off", "12 mm")
const plate = (x) => {
  const s = sketch(), r = rect(s, x, 0, x + 6, 4), d = s.sketchDimensions, O = F.DimensionOrientations
  s.geometricConstraints.addHorizontal(r.item(0)); s.geometricConstraints.addVertical(r.item(1)); s.geometricConstraints.addParallel(r.item(2), r.item(0)); s.geometricConstraints.addParallel(r.item(3), r.item(1))
  r.item(0).startSketchPoint.isFixed = true
  d.addDistanceDimension(r.item(0).startSketchPoint, r.item(0).endSketchPoint, O.HorizontalDimensionOrientation, point(x + 2, -1, 0)).parameter.expression = "wide"
  d.addDistanceDimension(r.item(1).startSketchPoint, r.item(1).endSketchPoint, O.VerticalDimensionOrientation, point(x + 8, 1, 0)).parameter.expression = "deep"
  return extrude(prof(s), "10 mm").bodies.item(0)
}
const edgeAt = (b, x, y, z = 1) => b.edges.toArray().reduce((p, q) => { const far = (e) => e.pointOnEdge.distanceTo(point(x, y, z)); return far(q) < far(p) ? q : p })
const put = (input, set, depth = "6 mm") => { input.setDistanceExtent(value(depth)); set(input); return holes.add(input) }
const simple = (d) => holes.createSimpleInput(value(d)), made = [], keep = (h) => { made.push(h); return h }
const a = plate(0), top = () => flat(a, "z", true)
keep(put(simple("5 mm"), (i) => i.setPositionByPlaneAndOffsets(top(), point(1, 1, 1), edgeAt(a, 0, 2), value("off"), edgeAt(a, 3, 0), value("8 mm"))))
keep(put(simple("4 mm"), (i) => i.setPositionByPlaneAndOffsets(top(), point(3, 3, 1), edgeAt(a, 6, 2), value("off"))))
keep(put(simple("4 mm"), (i) => { i.tipAngle = value("180 deg"); i.setPositionOnEdge(top(), edgeAt(a, 3, 0), F.HoleEdgePositions.EdgeMidPointPosition) }))
keep(put(simple("3 mm"), (i) => i.setPositionOnEdge(top(), edgeAt(a, 3, 4), F.HoleEdgePositions.EdgeStartPointPosition)))
keep(put(simple("2 mm"), (i) => i.setPositionOnEdge(top(), edgeAt(a, 3, 4), F.HoleEdgePositions.EdgeEndPointPosition)))
const b = plate(20), over = () => b.faces.toArray().find((f) => isPlane(f) && Math.abs(f.centroid.z - 1) < 1e-6), s = sketch(over()), c = s.modelToSketchSpace(point(22, 2, 1))
circle(s, c.x, c.y, 0.8); const boss = extrude(smallest(s), "5 mm", JOIN)
keep(put(simple("6 mm"), (i) => i.setPositionAtCenter(boss.endFaces.item(0), b.edges.toArray().find((e) => !isLine(e) && Math.abs(e.pointOnEdge.z - 1.5) < 1e-6)), "12 mm"))
keep(put(holes.createCounterboreInput(value("3 mm"), value("7 mm"), value("3 mm")), (i) => i.setPositionByPlaneAndOffsets(over(), point(24, 1, 1), edgeAt(b, 26, 2), value("off"), edgeAt(b, 23, 0), value("10 mm"))))
keep(put(holes.createCountersinkInput(value("3 mm"), value("6 mm"), value("90 deg")), (i) => i.setPositionByPlaneAndOffsets(over(), point(24, 3, 1), edgeAt(b, 26, 2), value("off"), edgeAt(b, 23, 4), value("10 mm"))))
keep(put(simple("4 mm"), (i) => { i.tipAngle = value("180 deg"); i.setPositionByPoint(over(), b.vertices.toArray().find((v) => v.geometry.distanceTo(point(20, 0, 1)) < 1e-6)) }))
const axes = () => made.map((h) => { const o = h.sideFaces.toArray().find((f) => f.geometry.surfaceType === C.SurfaceTypes.CylinderSurfaceType).geometry.origin; return [o.x, o.y] })
const seen = [measure(), axes()]
for (const [q, now] of [[wide, "80 mm"], [deep, "50 mm"], [off, "9 mm"], [wide, "60 mm"]]) { q.expression = now; seen.push(measure(), axes()) }
return seen
