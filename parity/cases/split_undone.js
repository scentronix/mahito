// A groove lists one half of a plate that a slot cut in two. With the slot half as deep the plate is one body
// again, and the half stands for it. With the slot through again the groove is on that half only.
box(12, 0, 13, 1, "10 mm"); box(0, 0, 10, 2, "10 mm")
const slot = box(4, -1, 4.5, 3, "10 mm", CUT)
const s = sketch(); rect(s, 0, 1.6, 4, 1.8)
const input = root.features.extrudeFeatures.createInput(prof(s), CUT)
input.setDistanceExtent(false, value("3 mm"))
input.participantBodies = root.bRepBodies.toArray().filter((b) => b.boundingBox.minPoint.x === 0)
root.features.extrudeFeatures.add(input)
slot.extentOne.distance.expression = "5 mm"
const shallow = measure()
slot.extentOne.distance.expression = "10 mm"
return [shallow, measure()]
