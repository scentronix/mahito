// The edge of a flat that is cut on a bar: its ends are on the round face.
rod(0, 0, 2, 1)
const s = sketch(); rect(s, 1.1, -3, 5, 3); extrude(prof(s), 1, CUT)
const top = body().edges.toArray().find((e) => e.geometry.objectType.endsWith("Line3D") && e.pointOnEdge.z > 0.99)
const input = root.features.filletFeatures.createInput(); input.addConstantRadiusEdgeSet(collection([top]), value(0.1), false)
root.features.filletFeatures.add(input)
return measure()
