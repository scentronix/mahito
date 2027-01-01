// Bodies that are moved in each of the six ways. They keep their names, follow what made them and what they
// were moved by, and what comes later works on them where they are by then.
const moves = root.features.moveFeatures, mm = (x) => value(`${x} mm`), P = (name, says, unit = "mm") => design.userParameters.add(name, value(says), unit, "")
const tall = P("tall", "10 mm"), away = P("away", "12 mm"), turn = P("turn", "25 deg", "deg")
const move = (bodies, set) => { const i = moves.createInput2(collection(bodies)); set(i); return moves.add(i) }
const block = (x) => box(x, 0, x + 2, 1, "tall").bodies.item(0), corner = (b, x, y, z) => b.vertices.toArray().find((v) => v.geometry.distanceTo(point(x, y, z)) < 1e-6)
const s = sketch(), way = line(s, point(0, -8, 0), point(3, -4, 0)), at = s.sketchPoints.add(point(23, 5, 0))
const a = block(0), b = block(5), c = block(10), d = block(15), e = block(20), f = block(25), g = block(30), h = rod(34, 0, 0.5, "tall").bodies.item(0)
const free = C.Matrix3D.create(); free.setToRotation(Math.PI / 6, vector(0.6, 0, 0.8), point(1, 0, 0)); free.translation = vector(0.3, 9, 0.2)
move([a], (i) => i.defineAsFreeMove(free))
move([b], (i) => i.defineAsTranslateXYZ(value("away"), mm(-3), mm(12.5), true))
move([c], (i) => i.defineAsTranslateAlongEntity(way, value("away")))
move([d], (i) => i.defineAsRotate(root.xConstructionAxis, value("turn")))
move([e], (i) => i.defineAsPointToPoint(corner(e, 22, 1, 1), at))
move([f], (i) => i.defineAsPointToPosition(corner(f, 27, 1, 1), value("260 mm + away"), mm(5), mm(0), true))
move([g, h], (i) => i.defineAsRotate(root.zConstructionAxis, value("-90 deg")))
// A hole through one that stands elsewhere by now.
const drill = sketch(); circle(drill, 7.2, 0.2, 0.3); const through = root.features.extrudeFeatures.createInput(prof(drill), CUT); through.setAllExtent(F.ExtentDirections.PositiveExtentDirection); root.features.extrudeFeatures.add(through)
const named = () => root.bRepBodies.toArray().map((x) => [x.name, measureBody(x)]), seen = [named(), moves.item(1).definition.xDistance.role, moves.item(3).definition.angle.role]
for (const [q, now] of [[tall, "16 mm"], [away, "15 mm"], [turn, "-40 deg"]]) { q.expression = now; seen.push(named()) }
return seen
