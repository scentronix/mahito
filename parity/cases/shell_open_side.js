// The faces that are opened stay where they are, also beside material that is left.
box(0, 0, 4, 3, "20 mm")
box(4, 1, 5, 2, "10 mm", JOIN)
const shells = root.features.shellFeatures, input = shells.createInput(collection([flat(body(), "x", true)]), false)
input.insideThickness = value("2 mm")
shells.add(input)
return measure()
