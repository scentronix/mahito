// The walls of a rod and of the hole across it.
rod(0, 0, 2, "40 mm")
const s = sketch(YZ), at = s.modelToSketchSpace(point(0, 0, 2)); circle(s, at.x, at.y, 0.3)
const input = root.features.extrudeFeatures.createInput(s.profiles.item(0), CUT)
input.setSymmetricExtent(value("80 mm"), true); root.features.extrudeFeatures.add(input)
const shells = root.features.shellFeatures, hollow = shells.createInput(collection([flat(body(), "z", true)]), false)
hollow.insideThickness = value("1 mm")
shells.add(hollow)
return measure()
