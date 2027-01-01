// A profile that turns while it goes up: beside its path, on it, round and half round, both ways about, down, and
// by more than a turn.
const half = (x) => { const s = sketch(), a = turning(s, point(x, 0, 0), point(x + 0.8, 0, 0), Math.PI); line(s, a.endSketchPoint, a.startSketchPoint); return prof(s) }
twist(rectAt(0, 0.5, 0.5, 2), upright(0, 0, 3), 90)
twist(rectAt(0, 0.6, 0.4, 10), upright(10, 0, 3), -45)
twist(circleAt(0, 0.5, 21.5), upright(20, 0, 2), 120)
twist(half(30), upright(30.2, 0, 3), 75)
twist(rectAt(0, 0.5, 0.45, 41), upright(40, 0, -3), 90)
twist(rectAt(0, 0.5, 0.35, 50), upright(50, 0, 4), 800)
twist(rectAt(0, 0.5, 0.3, 60.3), upright(60, 0, 3), 40)
return measure()
