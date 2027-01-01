// Copies that are moved away, a body taken out of the design, and bodies made larger and smaller about a corner,
// a point of a sketch and the origin. A copy follows what was done to its original before it, and nothing after.
const T = root.features, mm = (x) => value(`${x} mm`), tall = design.userParameters.add("tall", value("10 mm"), "mm", "")
const move = (bodies, y) => { const i = T.moveFeatures.createInput2(collection(bodies)); i.defineAsTranslateXYZ(mm(0), mm(y), mm(0), true); return T.moveFeatures.add(i) }
const scale = (bodies, about, k) => T.scaleFeatures.add(T.scaleFeatures.createInput(collection(bodies), about, value(k)))
const corner = (b, x, y, z) => b.vertices.toArray().find((v) => v.geometry.distanceTo(point(x, y, z)) < 1e-6)
const through = (x, y, r, only) => { const s = sketch(); circle(s, x, y, r); const i = T.extrudeFeatures.createInput(prof(s), CUT); i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); i.participantBodies = only; return T.extrudeFeatures.add(i) }
const plate = box(0, 0, 3, 2, "tall").bodies.item(0), other = box(4, 0, 5, 1, "6 mm").bodies.item(0), pin = rod(7, 0.5, 0.5, "15 mm").bodies.item(0); plate.name = "plate"
through(1, 1, 0.4, [plate])
const first = T.copyPasteBodies.add(plate); move([body(3)], 50)
T.copyPasteBodies.add(body(3)); move([body(4)], 50)
through(2.2, 1, 0.3, [plate])
const named = () => root.bRepBodies.toArray().map((x) => [x.name, measureBody(x)]), seen = [named()]
T.copyPasteBodies.add(collection([other, pin])); move([body(5), body(6)], 50); seen.push(named())
T.removeFeatures.add(other); seen.push(named())
const half = scale([plate], corner(plate, 3, 2, 1), "0.7"); scale([root.bRepBodies.itemByName("plate (1)")], root.originConstructionPoint, "1.5"); scale([pin], sketch().sketchPoints.add(point(8, 0, 0)), "1.23456789")
seen.push(half.scaleFactor.expression, T.scaleFeatures.item(2).scaleFactor.expression, half.scaleFactor.role, named())
half.scaleFactor.expression = "4/3"; tall.expression = "14 mm"; seen.push(named())
return seen
