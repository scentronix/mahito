box(1, 0, 3, 2, "10 mm")
const mirrors = root.features.mirrorFeatures
mirrors.add(mirrors.createInput(collection([body()]), YZ))
return measure()
