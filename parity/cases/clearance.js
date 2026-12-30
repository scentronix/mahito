// How far parts are from each other and what they have in common, where the assembly has them.
const place = (x, y, z) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, y, z); return m }
const part = (x, y, z, height, draw) => { const o = root.occurrences.addNewComponent(place(x, y, z)), own = o.component, s = own.sketches.add(own.xYConstructionPlane); draw(s); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(height), NEW); return o }
const block = (x, y, z, w = 2, d = 2, h = 4) => part(x, y, z, h, (s) => rect(s, -w, -d, w, d))
const shaft = (x, y, z, r = 1, h = 2) => part(x, y, z, h, (s) => circle(s, 0, 0, r))
const solid = (o) => o.bRepBodies.item(0)
const distance = (a, b) => app.measureManager.measureMinimumDistance(a, b).value
const common = (a, b) => { const input = design.createInterferenceInput(collection([a, b])); input.areCoincidentFacesIncluded = false; return design.analyzeInterference(input).toArray().map((r) => r.interferenceBody.volume) }
const both = (a, b) => ({ distance: distance(solid(a), solid(b)), parts: distance(a, b), common: common(solid(a), solid(b)) })

const out = {}
out.apart = both(block(0, 0, 0), shaft(5, 5, 1))
out.touching = both(block(20, 0, 0), block(24, 1, 1))
out.rounds_touch = both(shaft(40, 0, 0), shaft(42, 0, 1))
out.inside = both(block(60, 0, 0), shaft(60, 0, 1, 0.5, 1))
out.overlapping = both(block(80, 0, 0), shaft(82, 0, 1))

const hollow = block(100, 0, 0), walls = hollow.component.features.shellFeatures, input = walls.createInput(collection([hollow.component.bRepBodies.item(0)]), false)
input.insideThickness = value("5 mm"); walls.add(input)
out.in_the_cavity = both(hollow, shaft(100.2, 0, 0.9))

const near = block(120, 0, 0), round = shaft(126, 0, 1)
const side = solid(near).faces.toArray().find((f) => Math.abs(f.centroid.x - 122) < 1e-6), post = solid(near).edges.toArray().find((e) => along("z")(e) && e.startVertex.geometry.x > 121 && e.startVertex.geometry.y > 1)
const rim = solid(round).edges.toArray().find((e) => e.geometry.center.z > 2)
out.face_and_edge = [distance(side, rim), distance(post, rim), distance(side, solid(round)), distance(post, round)]

// The arm lies on the base, clear of the post. Turned a quarter it reaches into it.
const base = block(140, 0, 0, 2, 0.5, 1), arm = block(150, 0, 5, 2, 0.5, 1), stop = block(140, 2, 1, 2, 0.5, 1)
base.isGroundToParent = true; arm.isGroundToParent = false; stop.isGroundToParent = true
const flats = (o, last) => F.JointGeometry.createByPlanarFace(flat(solid(o), "z", last), null, F.JointKeyPointTypes.CenterKeyPoint)
const turn = root.joints.createInput(flats(arm, false), flats(base, true)); turn.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection); turn.isFlipped = true
const joint = root.joints.add(turn)
out.before_the_turn = both(arm, stop)
joint.jointMotion.rotationValue = Math.PI / 2
out.after_the_turn = both(arm, stop)
return out
