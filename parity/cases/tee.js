rod(0, 0, 1, "60 mm")
const s = sketch(YZ); s.sketchCurves.sketchCircles.addByCenterRadius(s.modelToSketchSpace(point(0, 0, 3)), 0.6)
extrude(prof(s), "30 mm", JOIN)
return measure()
