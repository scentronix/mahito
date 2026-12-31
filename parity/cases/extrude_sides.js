// Extrusions with two sides and what they start from: tapers on both, a distance on one and everything on the
// other, an offset, and walls, along a profile and along lines that do not close.
const X = F.ExtentDirections, W = F.ThinExtrudeWallLocation, list = root.features.extrudeFeatures
const dist = (d) => F.DistanceExtentDefinition.create(value(d)), all = () => F.ThroughAllExtentDefinition.create()
const plate = (x) => { const s = sketch(); rect(s, x, 0, x + 3, 2); return prof(s) }
const make = (profile, set, op = NEW) => { const input = list.createInput(profile, op); set(input); return list.add(input) }
make(plate(0), (i) => i.setSymmetricExtent(value("8 mm"), false, value("6 deg")))
make(plate(5), (i) => i.setTwoSidesExtent(dist("10 mm"), dist("4 mm"), value("-7.25 deg"), value("12 deg")))
const block = make(plate(10), (i) => i.setTwoSidesExtent(dist("10 mm"), dist("10 mm")))
const hole = sketch(); circle(hole, 11.5, 1, 0.4)
const cut = make(prof(hole), (i) => i.setTwoSidesExtent(dist("5 mm"), all(), value("0 deg"), value("3 deg")), CUT)
make(plate(15), (i) => { i.startExtent = F.OffsetStartDefinition.create(value("7 mm")); i.setOneSideExtent(dist("5 mm"), X.NegativeExtentDirection, value("5 deg")) })
make(plate(20), (i) => { i.setOneSideExtent(dist("10 mm"), X.PositiveExtentDirection, value("5 deg")); i.setThinExtrude(W.Side1, value("2 mm")) })
make(plate(25), (i) => { i.setTwoSidesExtent(dist("10 mm"), dist("5 mm")); i.setThinExtrude(W.Center, value("3 mm"), W.Center, value("3 mm")) })
const round = sketch(); circle(round, 31, 1, 1)
make(prof(round), (i) => { i.setSymmetricExtent(value("10 mm"), true); i.setThinExtrude(W.Side2, value("1.5 mm")) })
const open = sketch(), first = line(open, point(35, 0, 0), point(38, 0, 0)), second = line(open, first.endSketchPoint, point(38, 2, 0))
turning(open, point(37, 2, 0), second.endSketchPoint, Math.PI / 2)
make(root.createOpenProfile(first, true), (i) => { i.setDistanceExtent(false, value("10 mm")); i.setThinExtrude(W.Side1, value("2 mm")) })
const before = measure()
cut.extentOne.distance.expression = "8 mm"; block.extentTwo.distance.expression = "15 mm"
return [...before, ...measure()]
