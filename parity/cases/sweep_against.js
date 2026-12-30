// Walls that lie flat against each other are gone: in a square coil, and out and back round a half turn.
const bar = (y) => prof(facing((s, at) => rect(s, ...at(y - 0.5, -0.5), ...at(y + 0.5, 0.5))))
const s = sketch(), first = line(s, point(0, 0, 0), point(5, 0, 0)); let last = first
for (const [x, y] of [[5, 3], [2, 3], [2, 1], [4, 1]]) last = line(s, last.endSketchPoint, point(x, y, 0))
sweep(bar(0), first)
const t = sketch(), out = line(t, point(0, 10, 0), point(3, 10, 0)), turn = turning(t, point(3, 10.5, 0), out.endSketchPoint, Math.PI)
line(t, turn.endSketchPoint, point(0, 11, 0)); sweep(bar(10), out)
return measure()
