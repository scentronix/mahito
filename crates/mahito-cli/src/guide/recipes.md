# Recipes

Scripts that work, in a document of Mahito's and in Fusion alike. The first six build on one another:
a plate, driven by parameters, with holes and rounded corners.

## Parameters, and a sketch that follows them

```js
const params = design.userParameters
params.add("width", value("40 mm"), "mm", "along X")
params.add("depth", value("width * 5 / 8"), "mm", "along Y")
params.add("thickness", value("6 mm"), "mm", "")

const sketch = root.sketches.add(root.xYConstructionPlane)
sketch.name = "outline"
const lines = sketch.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(mm(40), mm(25), 0))
const [bottom, right, top, left] = lines.toArray()
const rules = sketch.geometricConstraints, dims = sketch.sketchDimensions
for (const line of [bottom, top]) rules.addHorizontal(line)
for (const line of [left, right]) rules.addVertical(line)
rules.addCoincident(bottom.startSketchPoint, sketch.originPoint)
const along = adsk.fusion.DimensionOrientations
dims.addDistanceDimension(bottom.startSketchPoint, bottom.endSketchPoint, along.HorizontalDimensionOrientation, point(2, -1, 0))
  .parameter.expression = "width"
dims.addDistanceDimension(right.startSketchPoint, right.endSketchPoint, along.VerticalDimensionOrientation, point(5, 1, 0))
  .parameter.expression = "depth"
return { constrained: sketch.isFullyConstrained, profiles: sketch.profiles.count }
```

## Extrude a profile into a body

```js
const sketch = root.sketches.itemByName("outline")
const distance = adsk.core.ValueInput.createByString("thickness")
const feature = root.features.extrudeFeatures.addSimple(sketch.profiles.item(0), distance, adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
feature.bodies.item(0).name = "plate"
return { feature: feature.name, volume: feature.bodies.item(0).volume }
```

## A hole through it: a circle on the top face, cut all the way

```js
const body = root.bRepBodies.itemByName("plate")
const flat = (face) => face.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType
const top = body.faces.toArray().filter(flat).sort((a, b) => b.pointOnFace.z - a.pointOnFace.z)[0]

const sketch = root.sketches.add(top)
const centre = sketch.modelToSketchSpace(point(mm(20), mm(12.5), top.pointOnFace.z))
sketch.sketchCurves.sketchCircles.addByCenterRadius(centre, mm(4))
// The face's own outline is in the sketch too, so there are two profiles. The circle's is the small one.
const profile = sketch.profiles.toArray().sort((a, b) => a.areaProperties().area - b.areaProperties().area)[0]

const extrudes = root.features.extrudeFeatures
const input = extrudes.createInput(profile, adsk.fusion.FeatureOperations.CutFeatureOperation)
input.setAllExtent(adsk.fusion.ExtentDirections.NegativeExtentDirection) // against the sketch's normal: into the body
return { feature: extrudes.add(input).name, faces: body.faces.count }
```

## Screw holes with a counterbore, one and three copies

```js
const body = root.bRepBodies.itemByName("plate")
const flat = (face) => face.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType
const top = body.faces.toArray().filter(flat).sort((a, b) => b.pointOnFace.z - a.pointOnFace.z)[0]

const sketch = root.sketches.add(top)
const at = sketch.sketchPoints.add(sketch.modelToSketchSpace(point(mm(6), mm(6), top.pointOnFace.z)))
const holes = root.features.holeFeatures
const input = holes.createCounterboreInput(value("3.4 mm"), value("6 mm"), value("2 mm"))
input.setPositionBySketchPoint(at)
input.setAllExtent(adsk.fusion.ExtentDirections.PositiveExtentDirection) // a hole goes into the body
const hole = holes.add(input)

const patterns = root.features.rectangularPatternFeatures, spacing = adsk.fusion.PatternDistanceType.SpacingPatternDistanceType
const grid = patterns.createInput(collection([hole]), root.xConstructionAxis, value("2"), value("width - 12 mm"), spacing)
grid.setDirectionTwo(root.yConstructionAxis, value("2"), value("depth - 12 mm"))
patterns.add(grid)
return { faces: body.faces.count }
```

## Round the upright corners

```js
const body = root.bRepBodies.itemByName("plate")
const flat = (face) => face.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType
const edges = collection()
for (const edge of body.edges) {
  const line = edge.geometry
  if (line.curveType !== adsk.core.Curve3DTypes.Line3DCurveType) continue
  const from = line.startPoint, to = line.endPoint
  const upright = Math.abs(from.x - to.x) + Math.abs(from.y - to.y) < 1e-6
  if (upright && edge.faces.toArray().every(flat)) edges.add(edge) // a corner, not the seam of a hole
}
const fillets = root.features.filletFeatures, input = fillets.createInput()
input.edgeSetInputs.addConstantRadiusEdgeSet(edges, value("3 mm"), true)
return { feature: fillets.add(input).name, edges: edges.count }
```

## Change a parameter and see what comes of it

With `--probe` the answer comes back and the design stays as it was.

```js
const width = design.userParameters.itemByName("width"), body = root.bRepBodies.itemByName("plate")
const before = body.volume
width.expression = ma.params.width ?? "60 mm"
const box = root.bRepBodies.itemByName("plate").preciseBoundingBox
return { before, after: root.bRepBodies.itemByName("plate").volume, width_mm: (box.maxPoint.x - box.minPoint.x) * 10 }
```

## Two components and a joint

```js
const block = (name, x, size) => {
  const occurrence = root.occurrences.addNewComponent(adsk.core.Matrix3D.create())
  const component = occurrence.component
  component.name = name
  const sketch = component.sketches.add(component.xYConstructionPlane)
  sketch.sketchCurves.sketchLines.addTwoPointRectangle(point(x, 0, 0), point(x + mm(size), mm(size), 0))
  component.features.extrudeFeatures.addSimple(sketch.profiles.item(0), value("10 mm"), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
  return occurrence
}
const base = block("base", 0, 40), arm = block("arm", mm(60), 20)
base.isGroundToParent = true

// Faces reached through the occurrence are where they are in the assembly, which a joint needs.
const flats = (occurrence) => occurrence.bRepBodies.item(0).faces.toArray()
  .filter((face) => face.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType)
  .sort((a, b) => a.pointOnFace.z - b.pointOnFace.z)
const side = (face) => adsk.fusion.JointGeometry.createByPlanarFace(face, null, adsk.fusion.JointKeyPointTypes.CenterKeyPoint)

const input = root.joints.createInput(side(flats(arm)[0]), side(flats(base).at(-1))) // the first moves to the second
input.setAsRevoluteJointMotion(adsk.fusion.JointDirections.ZAxisJointDirection)
input.isFlipped = true // face to face; without it the two are in the same place
const joint = root.joints.add(input)
joint.name = "pivot"
joint.jointMotion.rotationValue = deg(30)

const box = arm.bRepBodies.item(0).preciseBoundingBox
return { joint: joint.name, arm_z: [box.minPoint.z, box.maxPoint.z] }
```

## A turned part

```js
const sketch = root.sketches.add(root.xZConstructionPlane)
const at = (r, z) => sketch.modelToSketchSpace(point(mm(r), 0, mm(z)))
const outline = [[0, 0], [12, 0], [12, 4], [5, 4], [5, 20], [0, 20]]
const lines = sketch.sketchCurves.sketchLines
const drawn = outline.map(([r, z], i) => lines.addByTwoPoints(at(r, z), at(...outline[(i + 1) % outline.length])))
const revolves = root.features.revolveFeatures
const input = revolves.createInput(sketch.profiles.item(0), drawn.at(-1), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
input.setAngleExtent(false, value("360 deg"))
const body = revolves.add(input).bodies.item(0)
body.name = "knob"
return { volume: body.volume, faces: body.faces.count }
```

## A bent pipe

The path is a sketch of lines and arcs that run into each other, and the profile looks along its
first line. `createPath` with `true` follows a single curve until more than one goes on, and takes a
collection as it is.

```js
const drawn = root.sketches.add(root.xYConstructionPlane), curves = drawn.sketchCurves
const first = curves.sketchLines.addByTwoPoints(point(0, 0, 0), point(mm(40), 0, 0))
const bend = curves.sketchArcs.addByCenterStartSweep(point(mm(40), mm(15), 0), first.endSketchPoint, deg(90))
curves.sketchLines.addByTwoPoints(bend.endSketchPoint, point(mm(55), mm(50), 0))
const section = root.sketches.add(root.yZConstructionPlane), rings = section.sketchCurves.sketchCircles
rings.addByCenterRadius(point(0, 0, 0), mm(6)); rings.addByCenterRadius(point(0, 0, 0), mm(5))
const wall = section.profiles.toArray().find((p) => p.profileLoops.count === 2)
const sweeps = root.features.sweepFeatures, path = root.features.createPath(first, true)
const pipe = sweeps.add(sweeps.createInput(wall, path, adsk.fusion.FeatureOperations.NewBodyFeatureOperation))
return { volume: pipe.bodies.item(0).volume, faces: pipe.faces.count }
```

## A thread on its shaft, and a tapped hole in its foot

The knob from above. A thread is told by its names, as in Fusion's dialog, and is not modelled: the
cylinder gets the diameter that thread has.

```js
const { ThreadInfo } = adsk.fusion, metric = "ISO Metric profile" // ThreadDataQuery.create() lists all there are
const faces = root.bRepBodies.itemByName("knob").faces.toArray()
const shaft = faces.find((face) => face.geometry.surfaceType === adsk.core.SurfaceTypes.CylinderSurfaceType && face.geometry.radius < mm(6))
const threads = root.features.threadFeatures
const input = threads.createInput(collection([shaft]), ThreadInfo.create(false, false, metric, "M10x1.5", "6g", true))
input.isFullLength = false
input.threadLength = value("12 mm") // from the end that the axis of the face points to, or see threadLocation
const thread = threads.add(input)

const foot = faces.find((face) => face.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType && face.pointOnFace.z < 1e-6)
const holes = root.features.holeFeatures, tapped = holes.createSimpleInput(value("4.2 mm"))
tapped.setPositionBySketchPoint(root.sketches.add(foot).originPoint)
tapped.setDistanceExtent(value("12 mm"))
tapped.setToTappedHole(ThreadInfo.create(false, true, metric, "M5x0.8", "6H", true))
tapped.setLengthAndOffset(value("10 mm"), value("0 mm")) // or isFullLength = true
const hole = holes.add(tapped)
return { thread: thread.name, shaft_mm: thread.faces.item(0).geometry.radius * 20, hole_mm: hole.sideFaces.item(0).geometry.radius * 20 }
```

## A tray of sheet metal

The rule of a component says how thick its sheets are and how they bend. This one begins with `Steel (mm)`: 2.5 mm
thick, with as large a bend radius. Any other component gets `Steel` with its first flange, and needs another
`twoBendReliefShape` before two bends can meet.

```js
const sheet = root.occurrences.addNewSheetMetalComponent(adsk.core.Matrix3D.create())
sheet.activate() // new flanges go into the active component
const tray = sheet.component, flanges = tray.features.flangeFeatures
tray.activeSheetMetalRule.thickness.expression = "2 mm" // or a parameter
const plan = tray.sketches.add(tray.xYConstructionPlane)
plan.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(mm(80), mm(50), 0))
const plate = flanges.add(flanges.createBaseFlangeInput([plan.profiles.item(0)])).bodies.item(0)
const rim = plate.edges.toArray().filter((e) => Math.abs(e.pointOnEdge.z - mm(2)) < 1e-6 && Math.abs(e.startVertex.geometry.z - e.endVertex.geometry.z) < 1e-6)
const walls = flanges.createEdgeFlangeInput(rim, value("15 mm")) // from the top edges they go up
walls.angle = value("80 deg") // from the plate on; without this 90
const made = flanges.add(walls)
design.activateRootComponent()
return { faces: made.bodies.item(0).faces.count, height_mm: made.definition.distance.value * 10 }
```

A contour flange follows open lines, each drawn from the end of the one before it, and the sheet is to their right:
`flanges.createContourFlangeInput([tray.createOpenProfile(firstLine, true)], value("40 mm"))`. For a hem, make
`tray.features.hemFeatures.createHemFeatureInput()`, then
`input.setFlatHem(edge, value("8 mm"), false, adsk.fusion.BendPositionTypes.StartEdgeBendPositionType)`. Its length is from
the outside of the bend.

For a slot across a bend, unfold, cut and refold. A cut in the bend itself has to be along and across it:

```js
const tray = root.occurrences.toArray().at(-1).component
const { unfoldFeatures, refoldFeatures, extrudeFeatures } = tray.features, body = tray.bRepBodies.item(0)
const input = unfoldFeatures.createInput(body.faces.toArray().find((f) => Math.abs(f.pointOnFace.z) < 1e-6)) // stays where it is
const [, one, other] = body.getBendFaces()
input.bendFaces = [...one, ...other] // both sides, or Fusion shows the refolded part elsewhere until `design.computeAll()`
const unfold = unfoldFeatures.add(input)
const plan = tray.sketches.add(tray.xYConstructionPlane)
plan.sketchCurves.sketchLines.addTwoPointRectangle(point(mm(70), mm(20), 0), point(mm(90), mm(30), 0))
const cut = extrudeFeatures.createInput(plan.profiles.item(0), adsk.fusion.FeatureOperations.CutFeatureOperation)
cut.setSymmetricExtent(value("10 mm"), true)
extrudeFeatures.add(cut)
refoldFeatures.add(refoldFeatures.createInput(unfold))
return { faces: body.faces.count }
```
