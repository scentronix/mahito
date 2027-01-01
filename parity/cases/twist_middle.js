// Arcs about the path in a profile that divides it into unequal parts: a bore, a round rim, a sector of a ring and a toothed wheel.
const bored = (s) => s.profiles.toArray().find((p) => p.profileLoops.count === 2)
const plate = (z, x) => { const s = layer(z); rect(s, x - 2, -2, x + 2, 2); circle(s, x, 0, 0.4); return bored(s) }
twist(plate(0.5, 0), spindle(0, 0, 2), 20)
twist(plate(0, 10), spindle(10, 0, 2), 40)
const rim = layer(0.7); circle(rim, 20, 0, 1.5); rect(rim, 19.5, -0.5, 20.5, 0.5); twist(bored(rim), spindle(20, 0, 2), 75)
const ring = layer(0.5), out = turning(ring, point(30, 0, 0), point(32, 0, 0), 2), into = turning(ring, point(30, 0, 0), point(31, 0, 0), 2)
line(ring, out.startSketchPoint, into.startSketchPoint); line(ring, out.endSketchPoint, into.endSketchPoint); twist(prof(ring), spindle(30, 0, 2), -60)
return measure()
