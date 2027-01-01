// Holes that stop at a plane or a face: the cylinder ends there and the tip lies behind it. They go along
// when that moves, cut all that is on the way or the chosen bodies, and go up from a plane turned round.
const holes = root.features.holeFeatures, tall = design.userParameters.add("tall", value("10 mm"), "mm", ""), low = design.userParameters.add("low", value("4 mm"), "mm", "")
const level = (() => { const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value("low")); return root.constructionPlanes.add(i) })()
const put = (face, at, set, d = "6 mm") => { const i = holes.createSimpleInput(value(d)); i.setPositionByPoint(face, point(...at)); set(i); return holes.add(i) }
const block = (x) => box(x, 0, x + 5, 4, "tall").bodies.item(0), a = block(0), b = block(10), c = block(20)
put(flat(a, "z", true), [1, 2, 1], (i) => i.setOneSideToExtent(level, false))
put(flat(a, "z", true), [3, 2, 1], (i) => { i.setOneSideToExtent(level, false); i.tipAngle = value("180 deg") })
put(flat(b, "z", true), [12, 2, 1], (i) => i.setOneSideToExtent(flat(b, "z", false), true))
const under = box(20, 0, 25, 4, "-8 mm").bodies.item(0), bottom = () => flat(under, "z", false)
put(flat(c, "z", true), [21, 2, 1], (i) => i.setOneSideToExtent(bottom(), false))
put(flat(c, "z", true), [23, 2, 1], (i) => { i.setOneSideToExtent(bottom(), false); i.participantBodies = [under] })
const d = block(30)
put(XY, [32, 2, 0], (i) => { i.isDefaultDirection = false; i.setDistanceExtent(value("3 mm")) })
const seen = [measure()]
for (const [q, now] of [[tall, "20 mm"], [low, "7 mm"]]) { q.expression = now; seen.push(measure()) }
return seen
