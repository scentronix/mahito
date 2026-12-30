// Different parts of a path at both sides of the profile: a line drawn each way, and one with a bend.
const parts = (one, two) => (input) => { input.distanceOne = value(one); input.distanceTwo = value(two) }
const go = (y, r, along, set) => sweep(prof(facing((s, at) => circle(s, ...at(y, 0), r))), along, NEW, set)
go(0, 0.3, line(sketch(), point(-4, 0, 0), point(6, 0, 0)), parts("0.5", "0.25"))
go(10, 0.4, line(sketch(), point(6, 10, 0), point(-4, 10, 0)), parts("0.5", "0.25"))
const s = sketch(), a = line(s, point(-3, 20, 0), point(2, 20, 0)); turning(s, point(2, 22, 0), a.endSketchPoint, Math.PI / 2)
go(20, 0.5, a, parts("0.8", "0.5"))
return measure()
