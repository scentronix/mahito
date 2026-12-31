// An intersection keeps to the upper of two plates when it gets deep enough to reach the lower one.
box(0, 0, 4, 4, "10 mm")
const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("10 mm"))
const on = sketch(root.constructionPlanes.add(level)); rect(on, 0, 0, 4, 4)
const high = extrude(prof(on), "10 mm").bodies.item(0)
const top = sketch(flat(high, "z", true)), at = top.modelToSketchSpace(point(2, 2, 2))
circle(top, at.x, at.y, 0.5)
const kept = extrude(smallest(top), "-5 mm", INTERSECT)
kept.extentOne.distance.expression = "-15 mm"
return measure()
