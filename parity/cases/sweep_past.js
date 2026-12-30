// A path that begins past the profile moves it from where it is: a bar along an arc, along an arc and
// a line, and along a line and an arc.
const bar = (y, h) => prof(facing((s, at) => rect(s, ...at(y - 0.2, -h), ...at(y + 0.2, h))))
const arc = (s, x, y, from) => turning(s, point(x, y + 5, 0), from ?? point(x, y, 0), Math.PI / 2)
sweep(bar(0, 0.2), arc(sketch(), 1, 0))
const s = sketch(), a = arc(s, 1, 20); line(s, a.endSketchPoint, point(6, 29, 0)); sweep(bar(20, 0.3), a)
const t = sketch(), b = line(t, point(1, 40, 0), point(3, 40, 0)); arc(t, 3, 40, b.endSketchPoint); sweep(bar(40, 0.4), b)
return measure()
