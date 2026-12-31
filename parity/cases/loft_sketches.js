// The origin and the axes of a new sketch on the flat faces of lofts: ends, sides of all kinds, walls and copies.
const list = (v) => [v.x, v.y, v.z], order = (a, b) => [0, 1, 2].map((i) => Math.round((a[i] - b[i]) * 1e4)).find((d) => d) || 0
const axes = (name, body) => [name, body.faces.toArray().filter(isPlane).map((f) => [list(f.centroid), f]).sort(([a], [b]) => order(a, b)).map(([at, f]) => {
  const s = root.sketches.addWithoutEdges(f)
  return { at, origin: list(s.origin), x: list(s.xDirection), y: list(s.yDirection) }
})]
// Four corners in space, in the order they are given, on a sketch in any plane.
const four = (s, ...corners) => {
  const [a, b, c, d] = corners.map((p) => { const q = s.modelToSketchSpace(point(...p)); return point(q.x, q.y, 0) })
  const one = line(s, a, b), two = line(s, one.endSketchPoint, c), three = line(s, two.endSketchPoint, d)
  line(s, three.endSketchPoint, one.startSketchPoint)
  return prof(s)
}
const turned = (z, a, b, x) => four(layer(z), ...[[-a, -b], [a, -b], [a, b], [-a, b]].map(([p, q]) => [x + p * Math.cos(Math.PI / 6) - q / 2, 1 + p / 2 + q * Math.cos(Math.PI / 6), z]))
const beside = (plane, d) => { const planes = root.constructionPlanes, i = planes.createInput(); i.setByOffset(plane, value(`${d * 10} mm`)); return sketch(planes.add(i)) }
const xz = (y, a, x) => four(beside(XZ, y), [x - a, y, 1], [x + a, y, 1], [x + a, y, 2 + a], [x - a, y, 2 + a]), out = []
const tell = (name, feature) => { out.push(axes(name, feature.bodies.item(0))); return feature }
const leaning = tell("turned by 30 degrees", loft([turned(0, 2, 1, 0), turned(3, 1.2, 0.8, 0)]))
tell("along y", loft([xz(1, 1.5, 10), xz(4, 1, 10)]))
tell("sketches at right angles", loft([rectAt(0, 1, 1, 20, 1), four(beside(YZ, 23), [23, 0, 2], [23, 2, 2], [23, 2, 4], [23, 0, 4])]))
tell("two sides flat between curves", loft([rectAt(0, 1, 1, 30), rectAt(3, 1, 1, 31.5)], NEW, (_, made) => made[0].setDirectionEndCondition(value("0 deg"), value("1"))))
tell("from a face", loft([box(39, -1, 41, 1, "10 mm").endFaces.item(0), rectAt(3, 0.6, 0.6, 40)]))
box(48, -2, 52, 2, "30 mm"); tell("a pocket", loft([rectAt(3, 1.5, 1.5, 50), rectAt(1, 1, 0.8, 50)], CUT))
const mirrors = root.features.mirrorFeatures
tell("a mirrored copy", mirrors.add(mirrors.createInput(collection([leaning.bodies.item(0)]), beside(YZ, -5).referencePlane)))
return out
