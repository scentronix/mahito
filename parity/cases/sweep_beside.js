// A profile beside the path goes along as if it were fixed to it, round a bend and round a corner.
sweep(prof(facing((s, at) => circle(s, ...at(0.8, 0.6), 0.5))), elbow())
const s = sketch(), a = line(s, point(0, 10, 0), point(3, 10, 0)); line(s, a.endSketchPoint, point(3, 14, 0))
sweep(prof(facing((s, at) => circle(s, ...at(9, 0.4), 0.5))), a)
return measure()
