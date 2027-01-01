// Makes one of every kind of thing the modeller knows, for the test that visits them all. Sheet metal has a
// script of its own, `crates/mahito-headless/src/sheet/everything.js`.
const F = adsk.fusion, C = adsk.core, V = (t) => C.ValueInput.createByString(t), P = point
const NEW = F.FeatureOperations.NewBodyFeatureOperation, CUT = F.FeatureOperations.CutFeatureOperation
const features = root.features, all = (...items) => collection(items)
design.userParameters.add("width", V("40 mm"), "mm", "how wide")

// a sketch with every curve, constraint and dimension
const s = root.sketches.add(root.xYConstructionPlane), { sketchLines: lines, sketchCircles: circles, sketchArcs: arcs } = s.sketchCurves
const r = lines.addTwoPointRectangle(P(0, 0, 0), P(4, 3, 0)), k = s.geometricConstraints, d = s.sketchDimensions
k.addHorizontal(r.item(0)); k.addVertical(r.item(1)); k.addParallel(r.item(2), r.item(0)); k.addPerpendicular(r.item(3), r.item(0))
k.addCoincident(r.item(0).startSketchPoint, s.originPoint)
d.addDistanceDimension(r.item(0).startSketchPoint, r.item(0).endSketchPoint, F.DimensionOrientations.HorizontalDimensionOrientation, P(2, -1, 0)).parameter.expression = "width"
d.addOffsetDimension(r.item(0), r.item(2), P(5, 1, 0))
const t = root.sketches.add(root.xZConstructionPlane), T = t.sketchCurves, tk = t.geometricConstraints, td = t.sketchDimensions
const c1 = T.sketchCircles.addByCenterRadius(P(10, 0, 0), 1), c2 = T.sketchCircles.addByCenterRadius(P(15, 0.2, 0), 1.2), c3 = T.sketchCircles.addByCenterRadius(P(15, 0.1, 0), 0.4)
const l1 = T.sketchLines.addByTwoPoints(P(9, 1.1, 0), P(15, 1.1, 0)), l2 = T.sketchLines.addByTwoPoints(P(9, 4, 0), P(12, 4.2, 0)), l3 = T.sketchLines.addByTwoPoints(P(13, 4, 0), P(16, 4.2, 0))
const axis = T.sketchLines.addByTwoPoints(P(20, -3, 0), P(20, 3, 0)), p1 = t.sketchPoints.add(P(18, 1, 0)), p2 = t.sketchPoints.add(P(22.1, 1.2, 0)), p3 = t.sketchPoints.add(P(10, 2.4, 0))
tk.addEqual(c1, c2); tk.addTangent(l1, c1); tk.addConcentric(c2, c3); tk.addCollinear(l2, l3); tk.addVertical(axis); tk.addSymmetry(p1, p2, axis); tk.addMidPoint(p3, l1)
tk.addHorizontalPoints(l2.startSketchPoint, l3.startSketchPoint); tk.addVerticalPoints(l1.startSketchPoint, l2.startSketchPoint)
td.addDiameterDimension(c1, P(10, 2, 0)); td.addRadialDimension(c3, P(16, 2, 0)); td.addAngularDimension(l1, axis, P(19, 2, 0))
T.sketchLines.addScribedPolygon(P(30, 0, 0), 6, 0, 1, true)
T.sketchArcs.addByCenterStartSweep(P(40, 0, 0), P(41, 0, 0), 1)
// ellipses and splines, which no body is made of
const bent = root.sketches.add(root.xYConstructionPlane), { sketchEllipses: ellipses, sketchEllipticalArcs: ovals, sketchFittedSplines: fitted, sketchControlPointSplines: steered } = bent.sketchCurves
const E = ellipses.add(P(2, -30, 0), P(5, -30, 0), P(2, -28.5, 0)), oval = ovals.addByAngle(P(9, -30, 0), C.Vector3D.create(3, 0, 0), C.Vector3D.create(0, 1, 0), 0.5, 1.2)
bent.sketchDimensions.addEllipseMajorRadiusDimension(E, P(1, -28, 0)); bent.sketchDimensions.addEllipseMinorRadiusDimension(E, P(1, -28, 0))
const curve = fitted.add(all(P(0, -35, 0), P(1, -34, 0), P(3, -35, 0))), pull = curve.activateTangentHandle(curve.endSketchPoint)
const guided = steered.add([P(0, -39, 0), P(1, -38, 0), P(3, -39, 0), P(4, -38, 0)], F.SplineDegrees.SplineDegreeThree)

// one of every feature
const make = (kind, ...args) => { const list = features[kind], input = list.createInput(...args.slice(0, -1)); args.at(-1)(input); return list.add(input) }
const block = make("extrudeFeatures", s.profiles.item(0), NEW, (i) => i.setTwoSidesExtent(F.DistanceExtentDefinition.create(V("20 mm")), F.DistanceExtentDefinition.create(V("1 mm"))))
const plane = root.constructionPlanes.createInput(); plane.setByOffset(root.xYConstructionPlane, V("50 mm"))
const above = root.sketches.add(root.constructionPlanes.add(plane)); above.sketchCurves.sketchCircles.addByCenterRadius(P(10, 10, 0), 1)
const rod = make("extrudeFeatures", above.profiles.item(0), NEW, (i) => i.setSymmetricExtent(V("20 mm"), true))
const turned = root.sketches.add(root.xZConstructionPlane); turned.sketchCurves.sketchLines.addTwoPointRectangle(P(-12, 0, 0), P(-11, 2, 0)); turned.sketchCurves.sketchCircles.addByCenterRadius(P(-15, 0, 0), 0.5)
make("revolveFeatures", turned.profiles.item(0), root.zConstructionAxis, NEW, (i) => i.setAngleExtent(false, V("90 deg")))
make("revolveFeatures", turned.profiles.item(1), root.zConstructionAxis, NEW, (i) => i.setAngleExtent(false, V("360 deg")))
const top = block.endFaces.item(0), holes = root.sketches.add(top)
const at = (x, y) => holes.sketchPoints.add(holes.modelToSketchSpace(P(x, y, 2)))
const drill = (input, x, y, end) => { input.setPositionBySketchPoint(at(x, y)); end(input); return features.holeFeatures.add(input) }
const plain = drill(features.holeFeatures.createSimpleInput(V("3 mm")), 1, 1, (i) => i.setDistanceExtent(V("8 mm")))
drill(features.holeFeatures.createCounterboreInput(V("3 mm"), V("6 mm"), V("2 mm")), 3, 1, (i) => i.setAllExtent(F.ExtentDirections.PositiveExtentDirection))
drill(features.holeFeatures.createCountersinkInput(V("3 mm"), V("6 mm"), V("90 deg")), 2, 2, (i) => i.setAllExtent(F.ExtentDirections.PositiveExtentDirection))
const upright = (e) => e.geometry?.curveType === 0 && Math.abs(e.startVertex.geometry.z - e.endVertex.geometry.z) > 2
const corners = block.bodies.item(0).edges.toArray().filter(upright).sort((a, b) => a.pointOnEdge.x - b.pointOnEdge.x || a.pointOnEdge.y - b.pointOnEdge.y)
const round = features.filletFeatures.createInput(); round.edgeSetInputs.addConstantRadiusEdgeSet(all(corners[0]), V("3 mm"), true); features.filletFeatures.add(round)
const bevel = features.chamferFeatures.createInput2(), sets = bevel.chamferEdgeSets
sets.addEqualDistanceChamferEdgeSet(all(corners[1]), V("2 mm"), true); sets.addTwoDistancesChamferEdgeSet(all(corners[2]), V("2 mm"), V("3 mm"), false, true); features.chamferFeatures.add(bevel)
make("shellFeatures", all(rod.endFaces.item(0)), true, (i) => { i.insideThickness = V("1 mm") })
make("mirrorFeatures", all(rod.bodies.item(0)), root.yZConstructionPlane, () => {})
make("rectangularPatternFeatures", all(rod.bodies.item(0)), root.xConstructionAxis, V("2"), V("30 mm"), F.PatternDistanceType.SpacingPatternDistanceType, (i) => i.setDirectionTwo(root.yConstructionAxis, V("2"), V("30 mm")))
make("circularPatternFeatures", all(plain), corners[3], (i) => { i.quantity = V("1") })
const ball = root.sketches.add(root.xZConstructionPlane), centre = P(0, -20, 0), B = ball.sketchCurves
B.sketchArcs.addByCenterStartSweep(centre, P(0, -21, 0), Math.PI); B.sketchLines.addByTwoPoints(P(0, -21, 0), P(0, -19, 0))
make("revolveFeatures", ball.profiles.item(0), root.zConstructionAxis, NEW, (i) => i.setAngleExtent(false, V("360 deg")))
const cone = root.sketches.add(root.xYConstructionPlane); cone.sketchCurves.sketchCircles.addByCenterRadius(P(30, 30, 0), 1)
const taper = make("extrudeFeatures", cone.profiles.item(0), NEW, (i) => { i.setDistanceExtent(false, V("5 mm")); i.taperAngle = V("-10 deg") })
const cutter = root.sketches.add(root.xZConstructionPlane); cutter.sketchCurves.sketchCircles.addByCenterRadius(cutter.modelToSketchSpace(P(30, 0, 0.2)), 0.1)
make("extrudeFeatures", cutter.profiles.item(0), CUT, (i) => i.setTwoSidesExtent(F.ThroughAllExtentDefinition.create(), F.ThroughAllExtentDefinition.create()))
// a slanted cut right through a rod, and one that stops half way
const pole = root.sketches.add(root.xYConstructionPlane); pole.sketchCurves.sketchCircles.addByCenterRadius(P(70, 0, 0), 1)
features.extrudeFeatures.addSimple(pole.profiles.item(0), V("60 mm"), NEW)
const slant = root.sketches.add(root.xZConstructionPlane), S = slant.sketchCurves.sketchLines, X = (x, z) => slant.modelToSketchSpace(P(x, 0, z))
const wedge = (a, b, c) => { const l = S.addByTwoPoints(a, b), m = S.addByTwoPoints(l.endSketchPoint, c); S.addByTwoPoints(m.endSketchPoint, l.startSketchPoint) }
wedge(X(68, 5), X(72, 6), X(68, 9)); wedge(X(68, 2), X(70, 3), X(68, 4))
make("extrudeFeatures", collection(slant.profiles.toArray()), CUT, (i) => i.setSymmetricExtent(V("50 mm"), false))
const slab = root.sketches.add(root.xYConstructionPlane); slab.sketchCurves.sketchCircles.addByCenterRadius(P(50, 0, 0), 1); slab.sketchCurves.sketchCircles.addByCenterRadius(P(51, 0, 0), 1)
const lean = features.extrudeFeatures.addSimple(slab.profiles.item(0), V("10 mm"), NEW), other = features.extrudeFeatures.addSimple(slab.profiles.item(1), V("10 mm"), NEW)
make("combineFeatures", lean.bodies.item(0), all(other.bodies.item(0)), () => {})
// along a path with a bend, for most of it
const way = root.sketches.add(root.xYConstructionPlane), W = way.sketchCurves, straight = W.sketchLines.addByTwoPoints(P(0, 60, 0), P(3, 60, 0))
W.sketchArcs.addByCenterStartSweep(P(3, 62, 0), straight.endSketchPoint, 1)
const across = root.sketches.add(root.yZConstructionPlane), mid = across.modelToSketchSpace(P(0, 60, 0)); across.sketchCurves.sketchCircles.addByCenterRadius(mid, 0.5)
make("sweepFeatures", across.profiles.item(0), features.createPath(straight, true), NEW, (i) => { i.distanceOne = V("0.8") })
make("pathPatternFeatures", all(rod.bodies.item(0)), features.createPath(straight, false), V("2"), V("5 mm"), F.PatternDistanceType.SpacingPatternDistanceType, () => {})

// a thread on a shaft, and a tapped hole
const bolt = root.sketches.add(root.xYConstructionPlane); bolt.sketchCurves.sketchCircles.addByCenterRadius(P(80, 0, 0), 0.5)
const shaft = features.extrudeFeatures.addSimple(bolt.profiles.item(0), V("30 mm"), NEW), query = F.ThreadDataQuery.create()
const [m10] = query.allDesignations(query.defaultMetricThreadType, "10.0")
make("threadFeatures", all(shaft.sideFaces.item(0)), F.ThreadInfo.create(false, false, query.defaultMetricThreadType, m10, "6g", true), (i) => { i.isFullLength = false; i.threadLength = V("20 mm"); i.threadOffset = V("2 mm") })
const tapped = features.holeFeatures.createSimpleInput(V("4.2 mm")), foot = root.sketches.add(shaft.endFaces.item(0))
tapped.setToTappedHole(F.ThreadInfo.create(false, true, query.defaultMetricThreadType, "M5x0.8", "6H", false)); tapped.setLengthAndOffset(V("8 mm"), V("0 mm"))
tapped.setPositionBySketchPoint(foot.sketchPoints.add(foot.modelToSketchSpace(P(80, 0, 3)))); tapped.setDistanceExtent(V("12 mm"))
features.holeFeatures.add(tapped).thread.threadInfo

// construction planes, axes and points, one for each way to make them
const drawing = root.sketches.add(root.xYConstructionPlane), one = drawing.sketchCurves.sketchLines.addByTwoPoints(P(81, 2, 0), P(83, 3, 0)), two = drawing.sketchCurves.sketchLines.addByTwoPoints(P(83, 3, 0), P(85, 1, 0))
const spot = drawing.sketchPoints.add(P(82, 1, 0)), hoop = drawing.sketchCurves.sketchCircles.addByCenterRadius(P(84, 4, 0), 0.5), wall = shaft.sideFaces.item(0), corner = block.bodies.item(0).vertices.item(0)
const { xYConstructionPlane: XY, xZConstructionPlane: XZ, yZConstructionPlane: YZ } = root
const construct = (kind, ways) => { for (const [way, ...from] of ways) { const input = root[kind].createInput(); input[`setBy${way}`](...from); root[kind].add(input) } }
construct("constructionPlanes", [
  ["OffsetThroughPoint", XY, corner], ["Angle", one, V("30 deg"), XY], ["TwoPlanes", XY, XZ], ["Tangent", wall, V("15 deg"), XZ],
  ["TangentAtPoint", wall, spot], ["ThreePoints", spot, hoop.centerSketchPoint, corner], ["TwoEdges", one, two], ["AngleOnCurvedFace", wall, V("30 deg"), XZ], ["DistanceOnPath", one, V("0.25")],
])
construct("constructionAxes", [["CircularFace", wall], ["Edge", one], ["TwoPoints", spot, corner], ["TwoPlanes", XY, XZ], ["NormalToFaceAtPoint", wall, spot], ["PerpendicularAtPoint", wall, spot]])
construct("constructionPoints", [["Point", corner], ["Center", hoop], ["TwoEdges", one, two], ["EdgePlane", one, YZ], ["ThreePlanes", XY, XZ, YZ], ["DistanceOnPath", one, V("0.5")]])
root.sketches.add(root.constructionPlanes.item(2)); F.JointGeometry.createByPoint(root.constructionPoints.item(0))

// an assembly with every joint
const place = (x) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, 100, 0); return m }
const part = (x) => {
  const occurrence = root.occurrences.addNewComponent(place(x)), own = occurrence.component, sketch = own.sketches.add(own.xYConstructionPlane)
  sketch.sketchCurves.sketchCircles.addByCenterRadius(P(0, 0, 0), 1); own.features.extrudeFeatures.addSimple(sketch.profiles.item(0), V("10 mm"), NEW)
  return occurrence
}
const flat = (occurrence, up) => occurrence.bRepBodies.item(0).faces.toArray().find((f) => f.geometry.surfaceType === 0 && (f.centroid.z > 0.5) === up)
const joint = (one, two, set) => { const input = root.joints.createInput(one, two); set(input); return root.joints.add(input) }
const side = (face) => F.JointGeometry.createByPlanarFace(face, null, F.JointKeyPointTypes.CenterKeyPoint)
const parts = [0, 10, 20, 30].map(part), away = root.occurrences.addExistingComponent(parts[0].component, place(50))
joint(side(flat(parts[1], false)), side(flat(parts[0], true)), (i) => i.setAsRigidJointMotion())
joint(side(flat(parts[2], false)), side(flat(parts[1], true)), (i) => i.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection))
const rim = flat(parts[3], false).edges.item(0)
joint(F.JointGeometry.createByCurve(rim, F.JointKeyPointTypes.CenterKeyPoint), side(flat(parts[2], true)), (i) => i.setAsSliderJointMotion(F.JointDirections.ZAxisJointDirection))

// values, inputs and options that only exist while they are held
const box = root.boundingBox, stl = design.exportManager.createSTLExportOptions(root, "x.stl"), step = design.exportManager.createSTEPExportOptions("x.step"), mf = design.exportManager.createC3MFExportOptions(root, "x.3mf")
features.shellFeatures.createInput(all(rod.bodies.item(0)), true); features.combineFeatures.createInput(lean.bodies.item(0), all(rod.bodies.item(0)))
F.ThroughAllExtentDefinition.create(); C.Point2D.create(1, 2); C.Plane.create(P(0, 0, 0), C.Vector3D.create(0, 0, 1))
app.activeViewport.camera; app.documents.item(0).products.item(0); s.profiles.item(0).areaProperties()
for (const c of [E, oval, curve, guided]) c.geometry
ma.interference(); ma.clearance(rod.bodies.item(0), parts[0]); app.measureManager.getOrientedBoundingBox(rod.bodies.item(0), C.Vector3D.create(1, 0, 0), C.Vector3D.create(0, 1, 0))
ma.inspect({ what: "summary,bodies,sketches,construction,parameters,threads,joints,timeline,components" })
return ma.measure()
