// Flat patches in outlines of curves, profiles and edges: which side of them is out, and how their edges run.
const ring = (x, y, turned = false) => { const at = [[x, y], [x + 3, y], [x + 3, y + 2], [x, y + 2]]; return SF.lines(sketch(), turned ? at.reverse() : at, true) }
SF.patch(ring(0, 0)[0]); SF.patch(ring(4, 0, true)[0]); SF.patch(ring(8, 0)[2])
SF.patch(collection(ring(12, 0))); SF.patch(collection(ring(16, 0, true).reverse()))
for (const [x, turned] of [[0, false], [4, true]]) SF.patch(prof(ring(x, 4, turned)[0].parentSketch))
SF.patch(root.features.createPath(ring(8, 4)[0], true)); SF.patch(circle(sketch(), 13, 5, 1))
{ const s = sketch(); rect(s, 16, 4, 20, 8); circle(s, 18, 6, 1); SF.patch(s.profiles.toArray().find((p) => p.profileLoops.count === 2)) }
SF.patch(SF.lines(sketch(XZ), [[0, 30], [3, 30], [3, 32], [0, 32]], true)[0])
{ const s = sketch(), l = line(s, point(22, 4, 0), point(24, 4, 0)); s.sketchCurves.sketchArcs.addByCenterStartSweep(point(23, 4, 0), l.endSketchPoint, Math.PI); SF.patch(l) }
// On the edges of surfaces and of a solid. The patch does not join them.
for (const [x, z] of [[0, 2], [4, 0]]) { const s = sketch(); rect(s, x, 10, x + 3, 12); SF.patch(SF.near(SF.extrude(prof(s), "20 mm").bodies.item(0), [x + 1.5, 10, z])[0]) }
for (const [x, z] of [[9, 2], [13, 0]]) SF.patch(SF.near(SF.extrude(SF.open(circle(sketch(), x, 11, 1)), "20 mm").bodies.item(0), [x + 1, 11, z])[0])
{ const b = box(16, 10, 19, 12, "10 mm").bodies.item(0); SF.patch(collection(SF.near(b, [17.5, 10, 1], [19, 11, 1], [17.5, 12, 1], [16, 11, 1]))) }
{
  const b = SF.extrude(SF.open(SF.lines(sketch(), [[20, 10], [23, 10], [23, 12]])[0]), "20 mm").bodies.item(0)
  const top = layer(2), l = line(top, top.modelToSketchSpace(point(23, 12, 2)), top.modelToSketchSpace(point(20, 10, 2)))
  SF.patch(collection([...SF.near(b, [21.5, 10, 2], [23, 11, 2]), l]))
}
return SF.all()
