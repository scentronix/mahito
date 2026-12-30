// A bearing block: a base with four counterbored holes, a housing with a bore and a bearing seat.
const params = design.userParameters
const define = (name, expression, note) => params.add(name, value(expression), "mm", note)
define("length", "90 mm", "Of the base")
define("depth", "36 mm", "Front to back")
define("base", "12 mm", "Thickness of the base")
define("axis", "38 mm", "Height of the bore above the ground")
define("bore", "20 mm", "The shaft goes through here")
define("seat", "32 mm", "Outside of the bearing")
define("housing", "48 mm", "Outside of the housing")

const { NewBodyFeatureOperation: NEW, JoinFeatureOperation: JOIN, CutFeatureOperation: CUT } = adsk.fusion.FeatureOperations
const extrudes = root.features.extrudeFeatures
const extrude = (profile, operation, set) => {
  const input = extrudes.createInput(profile, operation)
  set(input)
  return extrudes.add(input)
}

// The base, centred on the origin.
const plan = root.sketches.add(root.xYConstructionPlane)
plan.name = "base"
plan.sketchCurves.sketchLines.addCenterPointRectangle(point(0, 0, 0), point(mm(45), mm(18), 0))
const body = extrude(plan.profiles.item(0), NEW, (i) => i.setDistanceExtent(false, value("base"))).bodies.item(0)
body.name = "bearing block"

// The housing: seen from the front, a circle on a neck.
const front = root.sketches.add(root.xZConstructionPlane)
front.name = "housing"
const at = (x, z) => front.modelToSketchSpace(point(mm(x), 0, mm(z)))
const { sketchLines: lines, sketchArcs: arcs, sketchCircles: circles } = front.sketchCurves
const left = lines.addByTwoPoints(at(-24, 6), at(-24, 38)), right = lines.addByTwoPoints(at(24, 38), at(24, 6))
lines.addByTwoPoints(right.endSketchPoint, left.startSketchPoint)
arcs.addByCenterStartEnd(at(0, 38), left.endSketchPoint, right.startSketchPoint)
extrude(front.profiles.item(0), JOIN, (i) => i.setSymmetricExtent(value("depth"), true))

// The bore, all the way through, and the seat for the bearing from the front.
const { ThroughAllExtentDefinition: Through } = adsk.fusion
const round = (name, diameter, cut) => {
  const sketch = root.sketches.add(root.xZConstructionPlane)
  sketch.name = name
  const circle = sketch.sketchCurves.sketchCircles.addByCenterRadius(sketch.modelToSketchSpace(point(0, 0, mm(38))), mm(10))
  sketch.sketchDimensions.addDiameterDimension(circle, sketch.modelToSketchSpace(point(mm(30), 0, mm(60)))).parameter.expression = diameter
  return extrude(sketch.profiles.item(0), CUT, cut)
}
round("bore", "bore", (i) => i.setTwoSidesExtent(Through.create(), Through.create()))
const inwards = root.xZConstructionPlane.geometry.normal.y // the seat is half as deep as the housing
round("seat", "seat", (i) => i.setDistanceExtent(false, value(`${-Math.sign(inwards)} * depth / 2`)))

// Rounds: the corners of the base, and where the housing stands on it.
const { filletFeatures: fillets, chamferFeatures: chamfers, holeFeatures: holes } = root.features
const blend = (edges, radius) => {
  const input = fillets.createInput()
  input.edgeSetInputs.addConstantRadiusEdgeSet(collection(edges), value(radius), true)
  return fillets.add(input)
}
const near = (a, b) => Math.abs(a - b) < 1e-6
const ends = (edge) => [edge.startVertex.geometry, edge.endVertex.geometry]
const straight = body.edges.toArray().filter((e) => e.geometry.curveType === adsk.core.Curve3DTypes.Line3DCurveType)
const corners = straight.filter((e) => ends(e).every((p) => near(Math.abs(p.x), mm(45))) && !near(ends(e)[0].z, ends(e)[1].z))
blend(corners, "8 mm").name = "corners"
const feet = body.edges.toArray().filter((e) => e.startVertex && ends(e).every((p) => near(Math.abs(p.x), mm(24)) && near(p.z, mm(12))))
blend(feet, "6 mm").name = "feet"

// Four screws, sunk into the base.
const top = body.faces.toArray().filter((f) => near(f.pointOnFace.z, mm(12)) && f.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType)
const places = root.sketches.add(top[0])
places.name = "screws"
const spots = [-1, 1].flatMap((x) => [-1, 1].map((y) => places.sketchPoints.add(places.modelToSketchSpace(point(x * mm(37), y * mm(10), mm(12))))))
const screws = holes.createCounterboreInput(value("5.5 mm"), value("10 mm"), value("5.5 mm"))
screws.setPositionBySketchPoints(collection(spots))
screws.setAllExtent(adsk.fusion.ExtentDirections.PositiveExtentDirection)
holes.add(screws).name = "screw holes"

// Broken edges where the shaft and the bearing go in.
const mouths = body.edges.toArray().filter((e) => e.geometry.curveType === adsk.core.Curve3DTypes.Circle3DCurveType
  && near(Math.abs(e.geometry.center.y), mm(18)))
const input = chamfers.createInput2()
input.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection(mouths), value("1 mm"), false)
chamfers.add(input).name = "mouths"

return { volume: body.volume, faces: body.faces.count }
