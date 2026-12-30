// A leg of the path that lies in the plane of the profile. Round a closed path it is never minded,
// whichever side the path is made from; in an open one it has to be farther away than the start.
const round = (y, r) => prof(facing((s, at) => circle(s, ...at(y, 0), r)))
const sides = (y) => rect(sketch(), 0, y, 5, y + 3).toArray()
const inPlane = (l) => Math.abs(l.startSketchPoint.geometry.x) + Math.abs(l.endSketchPoint.geometry.x) < 1e-9
sweep(round(0.3, 0.2), sides(0).find((l) => !inPlane(l))); sweep(round(9.7, 0.25), sides(10).find(inPlane))
const s = sketch(), first = line(s, point(0, 20, 0), point(5, 20, 0)); let last = first
for (const [x, y] of [[5, 23], [0, 23], [0, 21]]) last = line(s, last.endSketchPoint, point(x, y, 0))
sweep(round(20.4, 0.15), first)
// The edge of a plate, cut along the four edges round its top.
const top = box(0, 30, 5, 33, "10 mm").bodies.item(0).faces.toArray().find((f) => isPlane(f) && f.centroid.z > 0.99)
sweep(prof(facing((s, at) => rect(s, ...at(30, 0.7), ...at(30.3, 1)))), collection(top.edges.toArray()), CUT)
return measure()
