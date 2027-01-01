// Joints on ends with a piece of a spline, a piece of an ellipse, both with lines, and a hole that does not count.
const place = (x) => { const m = C.Matrix3D.create(); m.translation = vector(x, 0, 0); return m }
const part = (x, draw, h) => { const o = root.occurrences.addNewComponent(place(x)), own = o.component, s = own.sketches.add(own.xYConstructionPlane); draw(s); own.features.extrudeFeatures.addSimple(s.profiles.toArray().sort((a, b) => area(b) - area(a))[0], value(h), NEW); return o }
const spot = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
const join = (a, b) => { const i = root.joints.createInput(spot(a, false), spot(b, true)); i.setAsRigidJointMotion(); root.joints.add(i) }
const spline = (s, all) => s.sketchCurves.sketchFittedSplines.add(collection(all.map(([a, b]) => point(a, b, 0))))
const arc = (s, from, by) => s.sketchCurves.sketchEllipticalArcs.addByAngle(point(0, 0, 0), vector(3, 1, 0), vector(-0.5, 1.5, 0), from, by)
const base = part(0, (s) => rect(s, 0, 0, 9, 7), "10 mm")
const parts = [
  (s) => { const c = spline(s, [[0, 2], [1, 3], [4, 2], [6, 3.5]]), a = line(s, c.startSketchPoint, point(0, 0, 0)), b = line(s, a.endSketchPoint, point(6, 0, 0)); line(s, b.endSketchPoint, c.endSketchPoint); circle(s, 5, 1, 0.5) },
  (s) => { const c = arc(s, 0.3, 2.2); line(s, c.startSketchPoint, c.endSketchPoint) },
  (s) => { const c = arc(s, 0.3, 4), a = line(s, c.startSketchPoint, point(0.5, 0.2, 0)); line(s, a.endSketchPoint, c.endSketchPoint) },
  (s) => { const c = arc(s, 0, 1.5); s.sketchCurves.sketchFittedSplines.add(collection([c.endSketchPoint, point(-2, 0, 0), point(0, -2, 0), c.startSketchPoint])) },
]
parts.forEach((draw, i) => join(part(20 + 10 * i, draw, `${5 + i} mm`), base))
return root.occurrences.toArray().map((o) => [measureBody(o.bRepBodies.item(0)), o.transform2.asArray()])
