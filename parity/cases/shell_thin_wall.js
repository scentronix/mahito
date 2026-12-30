// The wall around the hole runs into the wall of the box.
box(0, 0, 4, 4, "20 mm")
rod(0.8, 2, 0.5, "20 mm", CUT)
const shells = root.features.shellFeatures, input = shells.createInput(collection([flat(body(), "z", true)]), false)
input.insideThickness = value("2 mm")
shells.add(input)
return measure()
