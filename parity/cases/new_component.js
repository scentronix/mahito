// An extrusion of two profiles, one up to a face and a revolution, each into a component of its own. The first
// is made in a component, and is changed after that.
const APART = F.FeatureOperations.NewComponentFeatureOperation, host = root.occurrences.addNewComponent(C.Matrix3D.create()).component
host.name = "host"
const pair = host.sketches.add(host.xYConstructionPlane); rect(pair, 0, 0, 1, 1); rect(pair, 3, 0, 4, 1)
const input = host.features.extrudeFeatures.createInput(collection(pair.profiles.toArray()), APART); input.setDistanceExtent(false, value("10 mm"))
const both = host.features.extrudeFeatures.add(input), top = both.bodies.item(0).faces.toArray().find((f) => isPlane(f) && Math.abs(f.pointOnFace.z - 1) < 1e-6)
const high = box(6, 0, 7, 1, "30 mm").bodies.item(0), s = sketch(); rect(s, 8, 0, 9, 1)
const until = root.features.extrudeFeatures.createInput(prof(s), APART)
until.setOneSideExtent(F.ToEntityExtentDefinition.create(flat(high, "z", true), false, null), F.ExtentDirections.PositiveExtentDirection)
root.features.extrudeFeatures.add(until)
const r = sketch(); rect(r, 1, 4, 2, 5)
const turn = root.features.revolveFeatures.createInput(prof(r), root.yConstructionAxis, APART); turn.setAngleExtent(false, value("90 deg")); root.features.revolveFeatures.add(turn)
both.extentOne.distance.expression = "20 mm"
return design.allComponents.toArray().filter((c) => c.bRepBodies.count > 0).sort((a, b) => (b.name === root.name) - (a.name === root.name) || (a.name < b.name ? -1 : 1))
  .flatMap((c) => c.bRepBodies.toArray().map(measureBody).sort((a, b) => Math.round((a.centre[0] - b.centre[0]) * 1e3) || Math.round((a.centre[1] - b.centre[1]) * 1e3) || a.centre[2] - b.centre[2]))
