// A hole at a point keeps its distance to the middle of its face, and that is the middle of the box round
// the face along the axes of a sketch on it. On a slope it keeps its distance along that, and tilts with it.
// Fusion works out what a script does to a sketch point once it is told to.
const holes = root.features.holeFeatures
const put = (face, at, d = "3 mm") => { const i = holes.createSimpleInput(value(d)); i.setDistanceExtent(value("5 mm")); i.setPositionByPoint(face, at); return holes.add(i) }
const shape = (plane, pts, h) => {
  const s = sketch(plane), at = pts.map((p) => s.modelToSketchSpace(point(...p))), first = line(s, at[0], at[1]); let last = first
  for (const p of at.slice(2)) last = line(s, last.endSketchPoint, p)
  line(s, last.endSketchPoint, first.startSketchPoint)
  return [s, extrude(prof(s), h).bodies.item(0)]
}
const drag = (s, from, to) => { const q = s.sketchPoints.toArray().find((p) => p.worldGeometry.distanceTo(point(...from)) < 1e-6), a = s.modelToSketchSpace(point(...to)); q.move(vector(a.x - q.geometry.x, a.y - q.geometry.y, 0)) }
const [s, tri] = shape(XY, [[0, 0, 0], [5, 0, 0], [2, 4, 0]], "10 mm"), one = put(flat(tri, "z", true), point(2, 1, 1))
const [t, angle] = shape(XY, [[20, 0, 0], [25, 0, 0], [25, 1.5, 0], [22, 1.5, 0], [22, 4, 0], [20, 4, 0]], "10 mm"), two = put(flat(angle, "z", true), point(21, 1, 1))
const [u, wedge] = shape(XZ, [[40, 0, 0], [44, 0, 0], [44, 0, 2], [40, 0, 3]], "30 mm")
const slope = wedge.faces.toArray().find((f) => isPlane(f) && Math.abs(f.geometry.normal.x * f.geometry.normal.z) > 0.01), three = put(slope, point(41, slope.pointOnFace.y, 2.75))
const axes = () => [one, two, three].map((h) => { const { origin: o, axis: a } = h.sideFaces.item(0).geometry, k = o.x * a.x + o.y * a.y + o.z * a.z; return [o.x - k * a.x, o.y - k * a.y, o.z - k * a.z] })
const seen = [measure(), axes()], look = () => { design.computeAll(); seen.push(measure(), axes()) }
drag(s, [5, 0, 0], [7, 0, 0]); look(); drag(s, [2, 4, 0], [2, 6, 0]); look(); drag(s, [2, 6, 0], [3, 6, 0]); look()
drag(t, [22, 4, 0], [22.4, 4, 0]); look(); drag(t, [25, 0, 0], [26, 0, 0]); look()
drag(u, [44, 0, 2], [44, 0, 1]); look()
return seen
