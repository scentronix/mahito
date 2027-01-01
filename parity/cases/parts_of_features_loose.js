// Parts that extrusions made, in chains that nothing holds and with a pin after a joint.
const APART = F.FeatureOperations.NewComponentFeatureOperation
root.occurrences.addNewComponent(C.Matrix3D.create()) // The first of all is grounded by itself.
const part = (x, y) => { const s = sketch(); circle(s, x, y, 1); const all = root.features.extrudeFeatures, i = all.createInput(prof(s), APART); i.setDistanceExtent(false, value("20 mm")); const f = all.add(i); return root.occurrences.toArray().find((o) => o.component.id === f.parentComponent.id) }
const rim = (o, high) => F.JointGeometry.createByCurve(o.component.bRepBodies.item(0).edges.toArray().find((e) => e.pointOnEdge.z > 1 === high).createForAssemblyContext(o), F.JointKeyPointTypes.CenterKeyPoint)
const tie = (one, two, to) => { const i = root.joints.createInput(rim(one, false), rim(two, true)); i.angle = value("20 deg"); i.setAsSliderJointMotion(F.JointDirections.YAxisJointDirection); const j = root.joints.add(i); return () => { j.jointMotion.slideValue = to } }
const chain = (y, n) => Array.from({ length: n }, (_, k) => part(10 * k, y))
const [a, b, c] = chain(0, 3), [d, e, f] = chain(30, 3), [g, h, k] = chain(60, 3)
const drives = [tie(b, a, 0.4), tie(c, b, 0.3), tie(e, d, 0.4), tie(e, f, 0.3), tie(h, g, 0.4)]
g.isGrounded = true
drives.push(tie(k, h, 0.2))
for (const drive of drives) drive()
return root.occurrences.toArray().map((o) => o.transform2.asArray())
