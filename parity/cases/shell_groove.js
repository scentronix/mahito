// The round groove along the top gets wider in the walls, and its edges further apart.
box(0, 0, 3, 2, "20 mm")
const s = sketch(YZ), at = s.modelToSketchSpace(point(0, 1, 1.7)); circle(s, at.x, at.y, 0.5)
const input = root.features.extrudeFeatures.createInput(collection(s.profiles.toArray()), CUT)
input.setSymmetricExtent(value("80 mm"), true); root.features.extrudeFeatures.add(input)
const shells = root.features.shellFeatures, hollow = shells.createInput(collection([flat(body(), "z")]), false)
hollow.insideThickness = value("1.5 mm")
shells.add(hollow)
return measure()
