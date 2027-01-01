// A hole across a twisted bar: edges that are no helix, between its sides and a cylinder.
twist(rectAt(0, 1, 1), spindle(0, 0, 3), 60)
const side = sketch(XZ), p = side.modelToSketchSpace(point(0.1, 0, 1.4)); circle(side, p.x, p.y, 0.4)
const across = root.features.extrudeFeatures.createInput(prof(side), CUT); across.setDistanceExtent(true, value("60 mm")); root.features.extrudeFeatures.add(across)
return measure()
