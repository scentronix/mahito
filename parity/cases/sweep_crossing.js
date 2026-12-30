// A path that crosses itself makes one body.
const s = sketch(), a = line(s, point(0, 0, 0), point(10, 0, 0)), b = line(s, a.endSketchPoint, point(10, 5, 0)), c = line(s, b.endSketchPoint, point(5, 5, 0))
line(s, c.endSketchPoint, point(5, -5, 0))
sweep(prof(facing((s, at) => circle(s, ...at(0, 0), 0.2))), a)
return measure()
