const s = sketch(), a = s.sketchCurves.sketchArcs
const right = a.addByCenterStartSweep(point(3, 0, 0), point(3, -1, 0), Math.PI)
const left = a.addByCenterStartSweep(point(0, 0, 0), point(0, 1, 0), Math.PI)
line(s, left.endSketchPoint, right.startSketchPoint); line(s, right.endSketchPoint, left.startSketchPoint)
extrude(prof(s), "5 mm")
return measure()
