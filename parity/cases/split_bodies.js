// Bodies cut in two. What is behind the tool stays the body it was, and the other piece is a new one: by a plane
// that moves, a flat face, a line drawn either way, a circle and the outside of a cylinder, and two at once.
const splits = root.features.splitBodyFeatures, at = design.userParameters.add("at", value("30 mm"), "mm", "")
const split = (bodies, tool) => splits.add(splits.createInput(bodies, tool, true))
const plane = (base, x) => { const i = root.constructionPlanes.createInput(); i.setByOffset(base, value(x)); return root.constructionPlanes.add(i) }
const bar = (y, h = "10 mm") => box(0, y, 5, y + 1, h).bodies.item(0), plate = (y) => box(0, y, 4, y + 4, "10 mm").bodies.item(0)
const cut = plane(YZ, "at"), one = bar(0); one.name = "bar"
split(one, cut)
const two = bar(2), three = bar(4, "6 mm"); split(collection([three, two]), cut)
split(bar(6), line(sketch(), point(3, 6, 0), point(3, 7, 0)))
split(bar(8), line(sketch(), point(2, 9, 0), point(2.5, 8, 0)))
split(bar(10), flat(box(2.5, 12, 7, 13, "10 mm").bodies.item(0), "x", false))
const s = sketch(); split(plate(15), circle(s, 1, 16, 0.5))
const post = rod(4, 24, 1.5, "20 mm").bodies.item(0); split(plate(20), barrel(post, 1.5))
split(rod(9, 20, 1, "10 mm").bodies.item(0), plane(YZ, "95 mm"))
const named = () => root.bRepBodies.toArray().map((x) => [x.name, measureBody(x)]), seen = [named()]
// The pieces stay who they are, and a later cut through one of them stays with it.
const hole = sketch(); circle(hole, 4.3, 0.5, 0.2); const input = root.features.extrudeFeatures.createInput(prof(hole), CUT); input.setAllExtent(F.ExtentDirections.PositiveExtentDirection); input.participantBodies = [root.bRepBodies.itemByName("bar (1)")]; root.features.extrudeFeatures.add(input)
for (const now of ["15 mm", "40 mm", "30 mm"]) { at.expression = now; seen.push(named()) }
return seen
