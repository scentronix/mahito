// Closed paths leave no ends: a racetrack, a square with sharp corners, and a circle.
const s = sketch(), a = line(s, point(-2, 0, 0), point(2, 0, 0)), b = turning(s, point(2, 1, 0), a.endSketchPoint, Math.PI)
turning(s, point(-2, 1, 0), line(s, b.endSketchPoint, point(-2, 2, 0)).endSketchPoint, Math.PI)
sweep(prof(facing((s, at) => circle(s, ...at(0, 0), 0.3))), a)
const t = sketch(), c = line(t, point(-2, 10, 0), point(2, 10, 0)), d = line(t, c.endSketchPoint, point(2, 14, 0)), e = line(t, d.endSketchPoint, point(-2, 14, 0))
line(t, e.endSketchPoint, c.startSketchPoint)
sweep(prof(facing((s, at) => circle(s, ...at(10, 0), 0.3))), c)
sweep(prof(facing((s, at) => circle(s, ...at(20, 0), 0.4))), circle(sketch(), 0, 22, 2))
return measure()
