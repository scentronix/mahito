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
// Through sections in order. `set` gets the input and its sections.
const loft = (sections, op = NEW, set = () => {}) => {
  const list = root.features.loftFeatures, input = list.createInput(op), made = sections.map((s) => input.loftSections.add(s))
  set(input, made)
  return list.add(input)
}
// A sketch on a plane this many centimetres up.
const layer = (z) => { const planes = root.constructionPlanes, input = planes.createInput(); input.setByOffset(XY, value(`${z * 10} mm`)); return sketch(z === 0 ? XY : planes.add(input)) }
const circleAt = (z, r, x = 0, y = 0) => { const s = layer(z); circle(s, x, y, r); return prof(s) }
const rectAt = (z, a, b = a, x = 0, y = 0) => { const s = layer(z); rect(s, x - a, y - b, x + a, y + b); return prof(s) }
const pointAt = (z, x = 0, y = 0) => layer(z).sketchPoints.add(point(x, y, 0))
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

// Sheet metal, in the active component.
const SM = {
  home: () => design.activeComponent,
  flanges: () => SM.home().features.flangeFeatures,
  rule: () => SM.home().activeSheetMetalRule,
  // What two bends that meet get in a component made for sheet metal. In any other their relief is round.
  trim() { SM.rule().twoBendReliefShape = F.TwoBendReliefShapes.TrimToBendTwoBendReliefShape },
  // A closed line through these points, or round a rectangle told by two corners.
  outline(at, plane = SM.home().xYConstructionPlane) {
    const s = SM.home().sketches.add(plane), lines = s.sketchCurves.sketchLines
    if (at.length === 4 && !Array.isArray(at[0])) { rect(s, ...at); return s }
    const first = lines.addByTwoPoints(point(...at[0], 0), point(...at[1], 0)); let last = first
    for (const p of at.slice(2)) last = lines.addByTwoPoints(last.endSketchPoint, point(...p, 0))
    lines.addByTwoPoints(last.endSketchPoint, first.startSketchPoint)
    return s
  },
  base(at, side = "SideOne", plane) {
    const input = SM.flanges().createBaseFlangeInput([prof(SM.outline(at, plane))])
    input.orientation = F.FlangeOrientations[`${side}FlangeOrientation`]
    return SM.flanges().add(input)
  },
  // The straight edge of the active component whose middle is nearest to a point.
  at(x, y, z) {
    const off = (e) => { const [a, b] = ends(e); return Math.hypot((a.x + b.x) / 2 - x, (a.y + b.y) / 2 - y, (a.z + b.z) / 2 - z) }
    const all = SM.home().bRepBodies.toArray().flatMap((b) => b.edges.toArray()).filter(isLine)
    return all.reduce((p, q) => (off(q) < off(p) ? q : p))
  },
  edge(edges, height, set = () => {}) {
    const input = SM.flanges().createEdgeFlangeInput([edges].flat(), value(height))
    set(input)
    return SM.flanges().add(input)
  },
  // Lines from point to point, each from the end of the one before it.
  path(at, plane = SM.home().xYConstructionPlane) {
    const lines = SM.home().sketches.add(plane).sketchCurves.sketchLines; let last
    for (const [i, p] of at.slice(1).entries()) last = lines.addByTwoPoints(last ? last.endSketchPoint : point(...at[i], 0), point(...p, 0))
    return lines.item(0)
  },
  contour(curves, width, set = () => {}) {
    const input = SM.flanges().createContourFlangeInput([SM.home().createOpenProfile(curves, true)], value(width))
    set(input)
    return SM.flanges().add(input)
  },
  // SM.hem("Open", edge, "8 mm", "2 mm"): the lengths in the order of that method.
  hem(shape, edge, ...given) {
    const at = given.at(-1) === "TangentToSide" ? given.pop() : "StartEdge", hems = SM.home().features.hemFeatures
    const input = hems.createHemFeatureInput()
    input[`set${shape}Hem`](edge, ...given.map(value), false, F.BendPositionTypes[`${at}BendPositionType`])
    return hems.add(input)
  },
}

// Surfaces. `SF.all` tells of every body also which way its faces look and its edges run.
const SF = {
  open: (curves, chain = true) => root.createOpenProfile(Array.isArray(curves) ? collection(curves) : curves, chain),
  extrude(profile, set) {
    const list = root.features.extrudeFeatures, input = list.createInput(profile, NEW)
    input.isSolid = false
    if (typeof set === "function") set(input); else input.setDistanceExtent(false, value(set))
    return list.add(input)
  },
  revolve(profile, axis, angle, both = false) {
    const list = root.features.revolveFeatures, input = list.createInput(profile, axis, NEW)
    input.isSolid = false; input.setAngleExtent(both, value(angle))
    return list.add(input)
  },
  // Lines from point to point of a sketch, each from the end of the one before it. Returns them.
  lines(s, at, closed = false) {
    const out = []
    for (const [i, p] of at.slice(1).entries()) out.push(line(s, i ? out.at(-1).endSketchPoint : point(...at[i], 0), point(...p, 0)))
    if (closed) out.push(line(s, out.at(-1).endSketchPoint, out[0].startSketchPoint))
    return out
  },
  arc: (s, a, b, c) => s.sketchCurves.sketchArcs.addByThreePoints(point(...a, 0), point(...b, 0), point(...c, 0)),
  // The edges of a body that are nearest to these points.
  near: (b, ...at) => at.map((p) => b.edges.toArray().map((e) => [e.pointOnEdge.distanceTo(point(...p)), e]).sort((x, y) => x[0] - y[0])[0][1]),
  patch(boundary) {
    const list = root.features.patchFeatures
    return list.add(list.createInput(boundary, NEW))
  },
  sheet: (at, plane = XY) => SF.patch(SF.lines(sketch(plane), at, true)[0]).bodies.item(0),
  // Takes away the cells that `goes` says so of: it gets the middle and the area of each.
  trim(tool, goes) {
    const list = root.features.trimFeatures, input = list.createInput(tool)
    for (const cell of input.bRepCells.toArray()) {
      const faces = cell.cellBody.faces.toArray(), area = faces.reduce((sum, f) => sum + f.area, 0)
      const [x, y, z] = ["x", "y", "z"].map((k) => faces.reduce((sum, f) => sum + f.centroid[k] * f.area, 0) / area)
      if (goes({ x, y, z, area })) cell.isSelected = true
    }
    return list.add(input)
  },
  // The type is 0 for natural, 1 for tangent and 2 for perpendicular.
  extend(edges, distance, type = 0, { chain = true, align = false } = {}) {
    const list = root.features.extendFeatures, input = list.createInput(collection(edges), value(distance), type, chain)
    if (align) input.extendAlignment = 1
    return list.add(input)
  },
  // The faces of a body whose middles are nearest to these points.
  sides: (b, ...at) => at.map((p) => b.faces.toArray().map((f) => [f.centroid.distanceTo(point(...p)), f]).sort((x, y) => x[0] - y[0])[0][1]),
  // `things` are faces or bodies. The type is 0 for sharp corners and 1 for round ones.
  offset(things, distance, type = 0, chain = true) {
    const list = root.features.offsetFeatures, input = list.createInput(collection([things].flat()), value(distance), NEW, chain)
    if (type) input.offsetType = type
    return list.add(input)
  },
  thicken(things, thickness, { both = false, type = 0, operation = NEW, chain = true } = {}) {
    const list = root.features.thickenFeatures, input = list.createInput(collection([things].flat()), value(thickness), both, operation, chain)
    if (type) input.thickenType = type
    return list.add(input)
  },
  stitch(bodies, tolerance = "0.01 mm", operation = NEW) {
    const list = root.features.stitchFeatures
    return list.add(list.createInput(collection(bodies), value(tolerance), operation))
  },
  // The bodies that are made by `make`.
  made(make) { const n = root.bRepBodies.count; make(); return root.bRepBodies.toArray().slice(n) },
  key: (...numbers) => numbers.map((n) => String(Math.round(n * 1e3) + 5e5).padStart(8, "0")).join(),
  // A flat face by its normal, a round one by whether it looks away from what it goes round, 1 or -1, and its axis.
  looks(f) {
    const g = f.geometry, p = f.pointOnFace, n = f.evaluator.getNormalAtPoint(p)[1]
    if (isPlane(f)) return [n.x, n.y, n.z]
    const kind = SURFACE[g.surfaceType], o = g.origin, a = kind === "Sphere" ? { x: 0, y: 0, z: 0 } : g.axis
    const d = [p.x - o.x, p.y - o.y, p.z - o.z], up = d[0] * a.x + d[1] * a.y + d[2] * a.z, r = [d[0] - up * a.x, d[1] - up * a.y, d[2] - up * a.z]
    const way = kind === "Torus" ? r.map((x, i) => x * (1 - g.majorRadius / Math.hypot(...r)) + up * [a.x, a.y, a.z][i]) : r
    return [Math.sign(way[0] * n.x + way[1] * n.y + way[2] * n.z), a.x, a.y, a.z]
  },
  of(b) {
    const list = (all, key) => all.toArray().map((x) => [key(x), x]).sort((p, q) => (p[0] < q[0] ? -1 : 1)).map((x) => x[1])
    const faces = list(b.faces, (f) => SF.key(f.centroid.x, f.centroid.y, f.centroid.z, f.area))
    const two = b.edges.toArray().filter((e) => e.startVertex && ends(e)[0].distanceTo(ends(e)[1]) > 1e-6), at = (p) => [p.x, p.y, p.z]
    const edges = list({ toArray: () => two }, (e) => { const [p, q] = ends(e); return SF.key(p.x + q.x, p.y + q.y, p.z + q.z, e.length) })
    return {
      ...measureBody(b), solid: b.isSolid, free: b.edges.toArray().filter((e) => e.faces.count === 1).length,
      looks: faces.map((f) => [f.area, SF.looks(f)].flat()), runs: edges.map((e) => ends(e).flatMap(at)),
    }
  },
  all: () => root.bRepBodies.toArray().map(SF.of),
}
