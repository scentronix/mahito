box(0, 0, 4, 3, "20 mm")
fillet(body().edges.toArray().filter(along("z")), "5 mm")
const shells = root.features.shellFeatures
const input = shells.createInput(collection([flat(body(), "z", true)]), false)
input.insideThickness = value("2 mm")
shells.add(input)
return measure()
