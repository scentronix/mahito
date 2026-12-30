# Recipes

Each of these is a complete script. Lengths are centimetres: `mm(10)` is 1.

## A user parameter, and a sketch driven by it

```js
const params = design.userParameters
const width = params.itemByName("width") ?? params.add("width", value("40 mm"), "mm", "plate width")
const sketch = root.sketches.add(root.xYConstructionPlane)
sketch.name = "outline"
const lines = sketch.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(mm(40), mm(25), 0))
const dims = sketch.sketchDimensions
const dim = dims.addDistanceDimension(lines.item(0).startSketchPoint, lines.item(0).endSketchPoint,
  adsk.fusion.DimensionOrientations.HorizontalDimensionOrientation, point(mm(20), mm(-5), 0))
dim.parameter.expression = "width"
return { width: width.expression, profiles: sketch.profiles.count }
```

## Extrude a profile into a new body

```js
const sketch = root.sketches.itemByName("outline")
const extrudes = root.features.extrudeFeatures
const input = extrudes.createInput(sketch.profiles.item(0), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
input.setDistanceExtent(false, value("6 mm"))
const feature = extrudes.add(input)
feature.bodies.item(0).name = "plate"
return { feature: feature.name, volume: feature.bodies.item(0).volume }
```

## A hole through a body: sketch a circle on a face, cut through all

```js
const body = root.bRepBodies.itemByName("plate")
// The planar face with the highest Z: the top.
const top = body.faces.toArray()
  .filter(f => f.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType)
  .sort((a, b) => b.centroid.z - a.centroid.z)[0]
const sketch = root.sketches.add(top)
const centre = sketch.modelToSketchSpace(point(mm(10), mm(12.5), top.centroid.z))
sketch.sketchCurves.sketchCircles.addByCenterRadius(centre, mm(2.5))
// The circle's own profile is the one with the smallest area.
const profile = sketch.profiles.toArray().sort((a, b) => a.areaProperties().area - b.areaProperties().area)[0]
const extrudes = root.features.extrudeFeatures
const input = extrudes.createInput(profile, adsk.fusion.FeatureOperations.CutFeatureOperation)
input.setAllExtent(adsk.fusion.ExtentDirections.NegativeExtentDirection)
return { feature: extrudes.add(input).name, faces: body.faces.count }
```

## Fillet the vertical corner edges of a body

```js
const body = root.bRepBodies.itemByName("plate")
const planar = (face) => face.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType
const edges = collection()
for (const edge of body.edges) {
  const a = edge.startVertex.geometry, b = edge.endVertex.geometry
  const vertical = Math.abs(a.x - b.x) < 1e-6 && Math.abs(a.y - b.y) < 1e-6
  // Between two flat faces: a corner of the plate, not the seam of a hole.
  if (vertical && edge.faces.toArray().every(planar)) edges.add(edge)
}
const fillets = root.features.filletFeatures
const input = fillets.createInput()
input.edgeSetInputs.addConstantRadiusEdgeSet(edges, value("3 mm"), true)
return { feature: fillets.add(input).name, edges: edges.count }
```

## Measure things

```js
const body = root.bRepBodies.item(0)
const box = body.boundingBox
const props = body.physicalProperties
return {
  size_mm: [box.maxPoint.x - box.minPoint.x, box.maxPoint.y - box.minPoint.y, box.maxPoint.z - box.minPoint.z].map(v => v * 10),
  volume_cm3: body.volume,
  mass_kg: props.mass,
  centre_of_mass: props.centerOfMass.asArray(),
  material: body.material.name,
}
```

## Change a parameter and see what it does, without keeping it

Run this with `probe`: the result comes back and the design is left as it was.

```js
const p = design.allParameters.itemByName(ma.params.name)
const before = root.bRepBodies.item(0).volume
p.expression = ma.params.expression
return { before, after: root.bRepBodies.item(0).volume }
```

## A new component with its own body

```js
const occurrence = root.occurrences.addNewComponent(adsk.core.Matrix3D.create())
const component = occurrence.component
component.name = "spacer"
const sketch = component.sketches.add(component.xYConstructionPlane)
sketch.sketchCurves.sketchCircles.addByCenterRadius(point(0, 0, 0), mm(5))
const extrudes = component.features.extrudeFeatures
const input = extrudes.createInput(sketch.profiles.item(0), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
input.setDistanceExtent(false, value("10 mm"))
extrudes.add(input)
return { component: component.name, bodies: component.bRepBodies.count }
```

## Two components and a joint between them

Faces reached through an occurrence (`occurrence.bRepBodies`) are in the assembly's space, which
is what a joint needs. `inspect joints` shows the result.

```js
const block = (name, x, size) => {
  const occurrence = root.occurrences.addNewComponent(adsk.core.Matrix3D.create())
  const component = occurrence.component
  component.name = name
  const sketch = component.sketches.add(component.xYConstructionPlane)
  sketch.sketchCurves.sketchLines.addTwoPointRectangle(point(x, 0, 0), point(x + mm(size), mm(size), 0))
  const extrudes = component.features.extrudeFeatures
  const input = extrudes.createInput(sketch.profiles.item(0), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
  input.setDistanceExtent(false, value("10 mm"))
  extrudes.add(input)
  return occurrence
}
const base = block("base", 0, 40)
const arm = block("arm", mm(60), 20)
base.isGroundToParent = true

// The flat faces of an occurrence's body, lowest first.
const flats = (occurrence) => occurrence.bRepBodies.item(0).faces.toArray()
  .filter(face => face.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType)
  .sort((a, b) => a.centroid.z - b.centroid.z)
const centre = adsk.fusion.JointKeyPointTypes.CenterKeyPoint
const underArm = adsk.fusion.JointGeometry.createByPlanarFace(flats(arm)[0], null, centre)
const onBase = adsk.fusion.JointGeometry.createByPlanarFace(flats(base).at(-1), null, centre)

const input = root.joints.createInput(underArm, onBase) // the first one moves to the second
input.setAsRevoluteJointMotion(adsk.fusion.JointDirections.ZAxisJointDirection)
input.isFlipped = true // the faces meet; without it the two parts share one space
const joint = root.joints.add(input)
joint.name = "pivot"
joint.jointMotion.rotationValue = deg(30)

const box = arm.bRepBodies.item(0).boundingBox
return { joint: joint.name, angle: joint.jointMotion.rotationValue, arm_z: [box.minPoint.z, box.maxPoint.z] }
```
