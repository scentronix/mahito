// Joints on flat ends with a spline or an ellipse round them: at the middle of the box round the end.
const place = (x) => { const m = C.Matrix3D.create(); m.translation = vector(x, 0, 0); return m }
const part = (x, draw, h) => { const o = root.occurrences.addNewComponent(place(x)), own = o.component, s = own.sketches.add(own.xYConstructionPlane); draw(s.sketchCurves); own.features.extrudeFeatures.addSimple(prof(s), value(h), NEW); return o }
const spot = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
const join = (a, b) => { const i = root.joints.createInput(spot(a, false), spot(b, true)); i.setAsRigidJointMotion(); root.joints.add(i) }
const base = part(0, (c) => c.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(9, 7, 0)), "10 mm")
const blob = part(20, (c) => { c.sketchFittedSplines.add(collection([[0, 0], [3, 1], [4, 4], [1, 3]].map(([x, y]) => point(x, y, 0)))).isClosed = true }, "15 mm")
const oval = part(30, (c) => c.sketchEllipses.add(point(1, 2, 0), point(3, 3, 0), point(0.5, 3, 0)), "5 mm")
join(blob, base); join(oval, blob)
return root.occurrences.toArray().map((o) => [measureBody(o.bRepBodies.item(0)), o.transform2.asArray()])
