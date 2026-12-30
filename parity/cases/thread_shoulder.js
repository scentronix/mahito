// The end of a shaft on a shoulder, and one with a flat on it.
rod(0, 0, 1, "10 mm")
const s = sketch(flat(body(), "z", true)), at = s.modelToSketchSpace(point(0, 0, 1)); circle(s, at.x, at.y, 0.5)
extrude(smallest(s), "20 mm", JOIN)
thread(barrel(body(), 0.5), screw("M10x1.5", "6g", false))
const milled = rod(5, 0, 0.5, "30 mm").bodies.item(0), t = sketch(); rect(t, 5.3, -1, 6, 1)
extrude(prof(t), "12 mm", CUT)
thread(barrel(milled, 0.5), screw("M10x1.25", "4g6g", false))
return measure()