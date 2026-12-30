const s = sketch(XZ)
const pts = [[0, 0], [4, 0], [4, 0.5], [0.5, 0.5], [0.5, 3], [0, 3]].map(([x, z]) => s.modelToSketchSpace(point(x, 0, z)))
let first = line(s, pts[0], pts[1]), prev = first
for (let i = 2; i < pts.length; i++) prev = line(s, prev.endSketchPoint, pts[i])
line(s, prev.endSketchPoint, first.startSketchPoint)
extrude(prof(s), "20 mm")
fillet(body().edges.toArray().filter(e => ends(e).every(p => Math.abs(p.x - 0.5) < 1e-6 && Math.abs(p.z - 0.5) < 1e-6)), "4 mm")
return measure()
