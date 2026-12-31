// Shared by every parity case: short builders over the API, and `measure`, which describes the
// result in terms any correct kernel agrees on.
const F = adsk.fusion, C = adsk.core
const NEW = F.FeatureOperations.NewBodyFeatureOperation, JOIN = F.FeatureOperations.JoinFeatureOperation
const CUT = F.FeatureOperations.CutFeatureOperation, INTERSECT = F.FeatureOperations.IntersectFeatureOperation
const XY = root.xYConstructionPlane, XZ = root.xZConstructionPlane, YZ = root.yZConstructionPlane
const sketch = (plane = XY) => root.sketches.add(plane)
const rect = (s, x0, y0, x1, y1) => s.sketchCurves.sketchLines.addTwoPointRectangle(point(x0, y0, 0), point(x1, y1, 0))
const circle = (s, x, y, r) => s.sketchCurves.sketchCircles.addByCenterRadius(point(x, y, 0), r)
const line = (s, a, b) => s.sketchCurves.sketchLines.addByTwoPoints(a, b)
const extrude = (profile, distance, op = NEW) => {
  const input = root.features.extrudeFeatures.createInput(profile, op)
  input.setDistanceExtent(false, value(distance))
  return root.features.extrudeFeatures.add(input)
}
const prof = (s, i = 0) => s.profiles.item(i)
const box = (x0, y0, x1, y1, h, op = NEW) => { const s = sketch(); rect(s, x0, y0, x1, y1); return extrude(prof(s), h, op) }
const rod = (x, y, r, h, op = NEW) => { const s = sketch(); circle(s, x, y, r); return extrude(prof(s), h, op) }
const area = (p) => p.areaProperties().area
const smallest = (s) => s.profiles.toArray().sort((a, b) => area(a) - area(b))[0]
const body = (i = 0) => root.bRepBodies.item(i)
const isPlane = (f) => f.geometry.surfaceType === C.SurfaceTypes.PlaneSurfaceType
const flat = (b, axis, last) => {
  const list = b.faces.toArray().filter(isPlane).sort((p, q) => p.centroid[axis] - q.centroid[axis])
  return last ? list.at(-1) : list[0]
}
const ends = (e) => [e.startVertex.geometry, e.endVertex.geometry]
const isLine = (e) => e.geometry?.curveType === C.Curve3DTypes.Line3DCurveType
const along = (axis) => (e) => { if (!isLine(e)) return false; const [a, b] = ends(e); return ["x", "y", "z"].every(k => k === axis || Math.abs(a[k] - b[k]) < 1e-6) }
const fillet = (edges, r, chain = true) => {
  const input = root.features.filletFeatures.createInput()
  input.edgeSetInputs.addConstantRadiusEdgeSet(collection(edges), value(r), chain)
  return root.features.filletFeatures.add(input)
}
const chamfer = (edges, d, chain = true) => {
  const input = root.features.chamferFeatures.createInput2()
  input.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection(edges), value(d), chain)
  return root.features.chamferFeatures.add(input)
}
const turning = (s, centre, start, sweep) => s.sketchCurves.sketchArcs.addByCenterStartSweep(centre, start, sweep)
// A profile along a curve and what follows on it.
const sweep = (profile, along, op = NEW, set = () => {}) => {
  const list = root.features.sweepFeatures, input = list.createInput(profile, root.features.createPath(along, true), op)
  set(input)
  return list.add(input)
}
// 3 cm along x, a quarter turn of radius 2 and 3 cm along y, from (x, y). Returns the first line.
const elbow = (x = 0, y = 0) => {
  const s = sketch(), first = line(s, point(x, y, 0), point(x + 3, y, 0)), turn = turning(s, point(x + 3, y + 2, 0), first.endSketchPoint, Math.PI / 2)
  line(s, turn.endSketchPoint, point(x + 5, y + 5, 0))
  return first
}
// A circle or a rectangle that looks along x, in the plane x = 0: by its middle, in y and z.
const facing = (draw) => { const s = sketch(YZ); draw(s, (y, z) => { const p = s.modelToSketchSpace(point(0, y, z)); return [p.x, p.y] }); return s }
// A thread by its names, on a face or in a hole.
const screw = (designation, kind, inside, right = true) => F.ThreadInfo.create(false, inside, /^M/.test(designation) ? "ISO Metric profile" : "ANSI Unified Screw Threads", designation, kind, right)
const barrel = (b, r) => b.faces.toArray().find((f) => f.geometry.surfaceType === C.SurfaceTypes.CylinderSurfaceType && Math.abs(f.geometry.radius - r) < 1e-6)
const thread = (faces, info, length, offset = "0 mm", low = false, right = true) => {
  const input = root.features.threadFeatures.createInput(collection([faces].flat()), info)
  if (!right) input.isRightHanded = false // what the info says does not count here
  if (length) {
    input.isFullLength = false; input.threadLength = value(length); input.threadOffset = value(offset)
    input.threadLocation = F.ThreadLocations[low ? "LowEndThreadLocation" : "HighEndThreadLocation"]
  }
  return root.features.threadFeatures.add(input)
}
const count = (list) => { const out = {}; for (const k of list.sort()) out[k] = (out[k] ?? 0) + 1; return out }
const SURFACE = Object.fromEntries(["Plane", "Cylinder", "Cone", "Sphere", "Torus", "EllipticalCylinder", "EllipticalCone", "Nurbs"].map(n => [C.SurfaceTypes[n + "SurfaceType"], n]))
const CURVE = Object.fromEntries(["Line3D", "Arc3D", "Circle3D", "Ellipse3D", "EllipticalArc3D", "InfiniteLine3D", "NurbsCurve3D"].map(n => [C.Curve3DTypes[n + "CurveType"], n]))
// Which way the round edges run, summed up: a joint on a rim faces that way. The seams between
// the fillets of a chain run either way.
const seam = (e) => { const kinds = e.faces.toArray().map((f) => f.geometry.surfaceType); return kinds.includes(C.SurfaceTypes.TorusSurfaceType) && !kinds.includes(C.SurfaceTypes.PlaneSurfaceType) }
const turns = (b) => b.edges.toArray().filter((e) => e.geometry !== null && [C.Curve3DTypes.Arc3DCurveType, C.Curve3DTypes.Circle3DCurveType].includes(e.geometry.curveType) && !seam(e))
  .reduce((sum, e) => { const n = e.geometry.normal; return [sum[0] + n.x * e.length, sum[1] + n.y * e.length, sum[2] + n.z * e.length] }, [0, 0, 0])
const measureBody = (b) => {
  // `volume`, `area` and `physicalProperties` of a body are rough where its edges are free-form.
  const props = b.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy), bb = b.boundingBox, c = props.centerOfMass
  return {
    volume: props.volume, area: props.area, centre: [c.x, c.y, c.z],
    min: [bb.minPoint.x, bb.minPoint.y, bb.minPoint.z], max: [bb.maxPoint.x, bb.maxPoint.y, bb.maxPoint.z],
    faces: count(b.faces.toArray().map(f => SURFACE[f.geometry.surfaceType])),
    edges: count(b.edges.toArray().map(e => e.geometry === null ? "None" : CURVE[e.geometry.curveType])),
    vertices: b.vertices.count, turns: turns(b),
  }
}
const measure = () => root.bRepBodies.toArray().map(measureBody).sort((a, b) => b.volume - a.volume || a.centre[0] - b.centre[0] || a.centre[1] - b.centre[1] || a.centre[2] - b.centre[2])
