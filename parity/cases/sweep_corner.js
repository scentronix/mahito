// Sharp corners are mitred: one square, one slight, and one of them for a square bar.
const s = sketch(), a = line(s, point(0, 0, 0), point(3, 0, 0)), b = line(s, a.endSketchPoint, point(3, 3, 0))
line(s, b.endSketchPoint, point(3.1, 7, 0))
sweep(prof(facing((s, at) => circle(s, ...at(0, 0), 0.5))), a)
const t = sketch(), c = line(t, point(0, 10, 0), point(3, 10, 0)); line(t, c.endSketchPoint, point(5, 13, 0))
sweep(prof(facing((s, at) => rect(s, ...at(9.5, -0.5), ...at(10.5, 0.5)))), c)
return measure()
