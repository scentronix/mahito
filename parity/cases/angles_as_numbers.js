// Angles given as numbers, which count to 0.1 degree: tapers of one and of two sides, revolutions one and both ways.
// The same as text counts as it is written.
const list = root.features.extrudeFeatures, spins = root.features.revolveFeatures, UP = F.ExtentDirections.PositiveExtentDirection
const dist = (d) => F.DistanceExtentDefinition.create(value(d))
const square = (x) => { const s = sketch(); rect(s, x, 0, x + 1, 1); return prof(s) }
const make = (x, set) => { const input = list.createInput(square(x), NEW); set(input); return list.add(input) }
make(0, (i) => i.setOneSideExtent(dist("10 mm"), UP, value(0.1)))
make(3, (i) => i.setOneSideExtent(dist("10 mm"), UP, value("0.1 rad")))
make(6, (i) => i.setTwoSidesExtent(dist("10 mm"), dist("20 mm"), value(0.1), value(-0.05)))
make(9, (i) => i.setSymmetricExtent(value("10 mm"), false, value(0.1234)))
const turn = (y, set) => { const s = sketch(); rect(s, 1, y, 2, y + 1); const input = spins.createInput(prof(s), root.yConstructionAxis, NEW); set(input); spins.add(input) }
turn(-3, (i) => i.setAngleExtent(false, value(1)))
turn(-6, (i) => i.setTwoSideAngleExtent(value(1), value(0.3)))
turn(-9, (i) => i.setAngleExtent(true, value(0.7)))
return measure()
