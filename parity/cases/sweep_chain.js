// What a path is made of: one curve is followed, until more than one goes on, and a collection is
// taken as it is. How many curves, and whether they close.
const told = (curves, chain) => { const p = root.features.createPath(curves, chain); return [p.count, p.isClosed] }
const s = sketch(), a = line(s, point(0, 0, 0), point(3, 0, 0)), b = line(s, a.endSketchPoint, point(3, 3, 0)); line(s, b.endSketchPoint, point(6, 3, 0))
const t = sketch(), sides = rect(t, 10, 0, 14, 3).toArray(), corner = sides[0].endSketchPoint, at = corner.geometry
const tail = line(t, corner, point(at.x + 2, at.y + 2, 0))
const out = [told(a, true), told(a, false), told(collection([a, b]), true), told(collection([a, b]), false), told(collection([a]), true), sides.map((side) => told(side, true)), told(tail, true)]
const next = line(t, tail.endSketchPoint, point(at.x + 3, at.y + 1, 0)); line(t, next.endSketchPoint, corner)
return [...out, told(sides[0], true), told(next, true)]
