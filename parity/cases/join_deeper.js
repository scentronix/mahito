// A rod joined to the upper of two plates keeps to it, also when it gets long enough to reach the lower one.
const level = (z) => { const input = root.constructionPlanes.createInput(); input.setByOffset(XY, value(z)); return sketch(root.constructionPlanes.add(input)) }
box(0, 0, 4, 4, "10 mm")
const on = level("10 mm"); rect(on, 0, 0, 4, 4)
extrude(prof(on), "10 mm")
const s = level("25 mm"); circle(s, 2, 2, 0.5)
const pin = extrude(prof(s), "-10 mm", JOIN)
pin.extentOne.distance.expression = "-18 mm"
return measure()
