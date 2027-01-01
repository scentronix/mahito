// A hole across and a flat on a twisted bar: edges that are no helix, between its sides and a plane or a cylinder.
twist(rectAt(0, 1, 1), upright(0, 0, 3), 60)
const slab = sketch(); rect(slab, 0.9, -3, 3, 3); extrude(prof(slab), "30 mm", CUT)
twist(rectAt(0, 1, 1, 10), upright(10, 0, 3), 60)
const side = sketch(XZ), p = side.modelToSketchSpace(point(10.1, 0, 1.4)); circle(side, p.x, p.y, 0.4)
const across = root.features.extrudeFeatures.createInput(prof(side), CUT); across.setDistanceExtent(true, value("60 mm")); root.features.extrudeFeatures.add(across)
return measure()
