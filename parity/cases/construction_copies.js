// Planes about round faces and against them, on pins that a pattern turned, on the mirror image of a pin and in
// the holes a mirror made. On each stands a pin 1 mm thick at (0.3, 0.7) of its sketch.
const planes = root.constructionPlanes, features = root.features
let pins = 0 // No two are as long, as some stand in the same place.
const pin = (kind, ...args) => { const i = planes.createInput(); i["setBy" + kind](...args); const s = root.sketches.addWithoutEdges(planes.add(i)); circle(s, 0.3, 0.7, 0.1); return extrude(prof(s), `${2 + (pins += 1) / 100} mm`) }
const small = () => root.bRepBodies.toArray().flatMap((b) => b.faces.toArray()).filter((f) => !isPlane(f) && Math.abs(f.geometry.radius - 0.5) < 1e-9)
  .sort((f, g) => ["x", "y", "z"].map((k) => Math.round((f.centroid[k] - g.centroid[k]) * 1e6)).find((d) => d !== 0) ?? 0) // copies come in another order here and there
const stand = (wall, ...from) => {
  for (const plane of from) { pin("Tangent", wall, value("30 deg"), plane); pin("AngleOnCurvedFace", wall, value("30 deg"), plane) }
  // Each point in a sketch of its own: one more in an early sketch costs Fusion the faces a mirror made.
  const { x, y } = wall.geometry.origin; pin("TangentAtPoint", wall, sketch().sketchPoints.add(point(x + 0.4, y + 0.3, 0)))
}
const list = features.circularPatternFeatures, turned = list.createInput(collection([rod(11, 2, 0.5, "10 mm")].map((e) => e.bodies.item(0))), root.zConstructionAxis)
turned.quantity = value("4"); list.add(turned)
for (const wall of small()) stand(wall, XZ, YZ)
// About X the axis of a copy goes another way.
const over = list.createInput(collection([rod(30, 0, 0.5, "10 mm").bodies.item(0)]), root.xConstructionAxis)
over.quantity = value("4"); list.add(over)
for (const wall of small().filter((f) => Math.abs(f.centroid.x - 30) < 1e-6)) pin("AngleOnCurvedFace", wall, value("30 deg"), Math.abs(wall.geometry.axis.z) > 0.5 ? XZ : XY)
const mirrors = features.mirrorFeatures, mirrored = mirrors.add(mirrors.createInput(collection([rod(50, 2, 0.5, "10 mm").bodies.item(0)]), YZ))
stand(mirrored.bodies.item(0).faces.toArray().find((f) => !isPlane(f)), XZ, YZ)
// Holes that a mirror made.
const block = box(-75, 0, -65, 4, "10 mm").bodies.item(0), s = sketch(); circle(s, -67, 2, 0.5)
const cut = extrude(prof(s), "10 mm", CUT), middle = planes.createInput(); middle.setByOffset(YZ, value("-700 mm"))
mirrors.add(mirrors.createInput(collection([cut]), planes.add(middle)))
for (const wall of small().filter((f) => f.geometry.origin.x < -60)) stand(wall, XZ, YZ)
// Slanting in every way.
for (const [x, y, z] of [[1, 2, 3], [3, -2, 1], [3, 1, 2]]) {
  const h = Math.hypot(x, y), hinge = line(sketch(), point(0, 90, 0), point(-y / h, 90 + x / h, 0)), i = planes.createInput(); i.setByAngle(hinge, value(`${Math.atan2(h, z) * 180 / Math.PI} deg`), XY)
  const on = root.sketches.addWithoutEdges(planes.add(i)); circle(on, 0, 0, 0.5)
  pin("AngleOnCurvedFace", extrude(prof(on), "10 mm").sideFaces.item(0), value("30 deg"), XY)
}
return measure()
