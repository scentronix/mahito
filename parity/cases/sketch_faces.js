// Sketches on six faces, in the sketch's own coordinates: a circle of 0.1 at (0.3, 0.7), 2 mm out.
// A body per pin: nothing is joined, so where a pin stands shows x, y and the origin of its sketch.
const face = (b, x, y, z) => b.faces.toArray().filter(isPlane).find((f) => { const c = f.centroid; return Math.hypot(c.x - x, c.y - y, c.z - z) < 1e-4 })
const pin = (f) => { const s = root.sketches.addWithoutEdges(f); circle(s, 0.3, 0.7, 0.1); return extrude(prof(s), "2 mm") }
// 1. a wall of a cut, first, while there is nothing else to cut: a slot from the top, going down
const slotted = box(0, 0, 4, 3, "20 mm").bodies.item(0)
const top = root.sketches.addWithoutEdges(flat(slotted, "z", true)); rect(top, 1, -1, 3, 4)
extrude(prof(top), "-10 mm", CUT)
pin(face(slotted, 1, 1.5, 1.5))
// 2. a side of a box that goes down
pin(face(box(0, 0, 3, 2, "-10 mm").bodies.item(0), 3, 1, -0.5))
// 3. the far end of a box drawn in XZ
const s3 = sketch(XZ); rect(s3, 0, 0, 2, 1); const b3 = extrude(prof(s3), "15 mm").bodies.item(0)
pin(flat(b3, "y", true))
// 4. the far end of a box on the slanted face of a wedge
const s4 = sketch(XZ), P = (x, z) => s4.modelToSketchSpace(point(x, 0, z))
const a = line(s4, P(-4, 0), P(-1, 0)), b = line(s4, a.endSketchPoint, P(-4, 2)); line(s4, b.endSketchPoint, a.startSketchPoint)
const wedge = extrude(prof(s4), "20 mm").bodies.item(0), slope = face(wedge, -2.5, 1, 1)
const s5 = root.sketches.addWithoutEdges(slope); rect(s5, 0, 0, 1, 1.5); const b4 = extrude(prof(s5), "10 mm").bodies.item(0)
pin(b4.faces.toArray().filter(isPlane).sort((p, q) => q.centroid.x + 1.5 * q.centroid.z - p.centroid.x - 1.5 * p.centroid.z)[0])
// 5. a chamfer
const b5 = box(5, 0, 8, 2, "10 mm").bodies.item(0)
chamfer(b5.edges.toArray().filter((e) => { const [p, q] = ends(e); return Math.abs(p.x - 8) < 1e-6 && Math.abs(q.x - 8) < 1e-6 && p.z > 0.9 && q.z > 0.9 }), "4 mm")
pin(face(b5, 7.8, 1, 0.8))
// 6. a mirrored copy: its side and its top
const b6 = box(1, 4, 3, 6, "10 mm").bodies.item(0), mirrors = root.features.mirrorFeatures
const copy = mirrors.add(mirrors.createInput(collection([b6]), YZ)).bodies.item(0)
pin(face(copy, -2, 4, 0.5)); pin(face(copy, -2, 5, 1))
return measure()
