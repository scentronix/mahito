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
// What is left to know of holes and whole bodies. Put parity/lib.js in front.
const T = root.features, mm = (x) => value(`${x} mm`), out = {}
const safe = (f) => { try { return f() } catch (e) { return `FAILED: ${e.message ?? e}` } }, ask = (name, f) => { out[name] = safe(f) }
const r = (x) => Math.round(x * 1e6) / 1e6 + 0, xyz = (p) => p && [r(p.x), r(p.y), r(p.z)]
const edges = (b) => b.edges.toArray().map((e) => { const g = e.geometry; if (!g) return ["no geometry"]; const kind = CURVE[g.curveType]; return [kind, xyz(e.startVertex.geometry), xyz(e.endVertex.geometry), ...(kind === "Line3D" ? [e.faces.count] : [xyz(g.center ?? null), xyz(g.normal ?? null), r(e.length)])] })
const plane = (base, x) => { const i = root.constructionPlanes.createInput(); i.setByOffset(base, mm(x)); return root.constructionPlanes.add(i) }
const slab = (x, y, a = 5, b = 2, h = "10 mm") => box(x, y, x + a, y + b, h).bodies.item(0), top = (b) => flat(b, "z", true), state = (f) => [f.name, f.healthState, safe(() => f.errorOrWarningMessage)]
const divide = (faces, tool) => T.splitFaceFeatures.add(T.splitFaceFeatures.createInput(collection([faces].flat()), tool, true))
const move = (b, set) => { const i = T.moveFeatures.createInput2(collection([b].flat())); set(i); return T.moveFeatures.add(i) }, right = (b, x) => move(b, (i) => i.defineAsTranslateXYZ(mm(x), mm(0), mm(0), true))
const scale = (b, k) => T.scaleFeatures.add(T.scaleFeatures.createInput(collection([b]), root.originConstructionPoint, value(k)))
const cut = (x, y, k, only, way = F.ExtentDirections.PositiveExtentDirection, on = XY) => { const s = sketch(on); circle(s, x, y, k); const i = T.extrudeFeatures.createInput(prof(s), CUT); i.setAllExtent(way); i.participantBodies = only; return T.extrudeFeatures.add(i) }
const mid = (b) => xyz(b.physicalProperties.centerOfMass), last = (n) => root.bRepBodies.toArray().slice(-n).map((b) => [b.name, r(b.volume), mid(b)])
// 1. How many numbers (d1, d2, ...) each takes: the number of a block made before, and of one made after.
ask("numbers", () => {
  const probe = () => { const e = T.extrudeFeatures.addSimple((() => { const s = sketch(); rect(s, 90, 90, 91, 91); return prof(s) })(), mm(1), NEW), n = Number(e.extentOne.distance.name.slice(1)); e.deleteMe(); return n }
  const b = slab(0, 20), two = () => slab(7, 20, 2, 1), told = [["nothing", probe(), probe()]]
  const of = (name, f) => { const from = probe(); const error = safe(() => { f(); return null }); told.push([name, from, probe(), error].filter((x) => x !== null)) }
  of("user parameter", () => design.userParameters.add("aa", mm(3), "mm", "")); of("cut all up", () => cut(1, 21, 0.1, [b])); of("cut all down", () => cut(2, 21, 0.1, [b], F.ExtentDirections.NegativeExtentDirection, plane(XY, 20)))
  of("plane", () => plane(XY, 33)); const c = two(), free = C.Matrix3D.create(); free.translation = vector(0, 0, 2); of("free move", () => move(c, (i) => i.defineAsFreeMove(free))); of("translate", () => right(c, 1))
  of("copy", () => T.copyPasteBodies.add(c)); of("scale", () => scale(c, "1.1")); of("remove", () => T.removeFeatures.add(c)); of("split", () => T.splitBodyFeatures.add(T.splitBodyFeatures.createInput(b, plane(YZ, 25), true))); of("divide", () => divide(top(b), plane(YZ, 15)))
  return told
})
// 2. Both parts of a divided side, and a block that goes on in both.
ask("slit", () => { const b = slab(0, 0), s = sketch(); divide(b.faces.toArray(), plane(YZ, 30)); rect(s, 2, 0, 4, 1); const i = T.extrudeFeatures.createInput(prof(s), JOIN); i.setDistanceExtent(false, mm(-10)); i.participantBodies = [b]; T.extrudeFeatures.add(i); return [b.faces.count, edges(b)] })
// 3. Where the circle of a hole begins: in a side, in the bottom, at a sketch point, in the other halves of space.
ask("rims", () => {
  const made = (b, face, at, along) => safe(() => { const i = T.holeFeatures.createSimpleInput(mm(10)); i.setPositionByPoint(face, point(...at)); i.setDistanceExtent(mm(5)); T.holeFeatures.add(i); return edges(b).filter((e) => e[0] !== "Line3D") }), b = box(20, 0, 24, 4, "40 mm").bodies.item(0)
  const told = [["x", false, [20, 2, 2]], ["x", true, [24, 2, 2]], ["y", false, [22, 0, 2]], ["y", true, [22, 4, 2]], ["z", false, [22, 2, 0]]].map(([w, far, at]) => made(b, flat(b, w, far), at))
  const c = slab(26, 0, 4, 4), s = sketch(plane(XY, 10)), i = T.holeFeatures.createSimpleInput(mm(10)); i.setPositionBySketchPoint(s.sketchPoints.add(point(28, 2, 0))); i.setDistanceExtent(mm(5)); i.participantBodies = [c]; T.holeFeatures.add(i); return [...told, edges(c).filter((e) => e[0] !== "Line3D")]
})
// 4. Where an ellipse begins once the face in it is divided.
ask("oval", () => { const s = sketch(); s.sketchCurves.sketchEllipses.add(point(40, 2, 0), point(43, 2, 0), point(40, 4, 0)); const b = extrude(prof(s), "10 mm").bodies.item(0); divide(top(b), plane(YZ, 410)); return b.edges.toArray().map((e) => [e.geometry.objectType.split("::").at(-1), xyz(e.startVertex.geometry), xyz(e.endVertex.geometry), r(e.length)]) })
// 5. A point on a construction plane that tilts twice: does it go by where it was given, or by where it came?
ask("tilts", () => {
  const hinge = line(sketch(), point(60, 0, 0), point(60, 4, 0)), i = root.constructionPlanes.createInput(); i.setByAngle(hinge, value("0 deg"), XY); const on = root.constructionPlanes.add(i); slab(60, 0, 5, 4)
  const j = T.holeFeatures.createSimpleInput(mm(3)); j.setDistanceExtent(mm(5)); j.setPositionByPoint(on, point(62, 1, 0)); j.isDefaultDirection = false; const h = T.holeFeatures.add(j), seen = [xyz(h.position)]
  for (const a of ["10 deg", "30 deg", "0 deg"]) { on.definition.angle.expression = a; seen.push([xyz(h.position), h.healthState]) } return seen
})
// 6. What is repeated of a feature once its body was scaled, split or moved.
ask("repeated", () => {
  const rows = T.rectangularPatternFeatures, maker = () => T.extrudeFeatures.item(T.extrudeFeatures.count - 1)
  const row = (what, n) => safe(() => { const f = rows.add(rows.createInput(collection([what].flat()), root.yConstructionAxis, value("2"), mm(30), F.PatternDistanceType.SpacingPatternDistanceType)), now = [state(f), last(n)]; f.deleteMe(); return now }), told = {}
  { const b = slab(70, 0, 1, 1), e = maker(); scale(b, "1.1"); told.scaled = row(e, 2) }
  { const b = slab(70, 10, 2, 1), e = maker(); T.splitBodyFeatures.add(T.splitBodyFeatures.createInput(b, plane(YZ, 705), true)); told.split = row(e, 3) }
  { const b = slab(70, 20, 2, 1), e = maker(), c = cut(70.5, 20.5, 0.2, [b]); right(b, 10); told.cut = row(c, 2); told.both = row([e, c], 2) }
  { const b = slab(70, 30, 2, 1), e = maker(), f = fillet([b.edges.toArray().find((x) => isLine(x) && Math.abs(x.startVertex.geometry.z - x.endVertex.geometry.z) > 0.5)], "2 mm"); right(b, 10); told.rounded = row([e, f], 2) }
  { const b = slab(70, 40, 2, 1); told.move = row(right(b, 10), 2); told.copy = row(T.copyPasteBodies.add(b), 2) }
  return told
})
// 7. What reads what, after a sketch under the hole has changed and the design was worked out.
ask("reads", () => {
  const s = sketch(); rect(s, 90, 0, 95, 4); const b = extrude(prof(s), "10 mm").bodies.item(0), i = T.holeFeatures.createSimpleInput(mm(3)); i.setDistanceExtent(mm(5)); i.setPositionByPoint(top(b), point(94, 3, 1)); const h = T.holeFeatures.add(i)
  const look = () => [xyz(h.position), safe(() => xyz(h.holePositionDefinition.point)), h.sideFaces.toArray().map((f) => xyz(f.geometry.origin)), xyz(b.boundingBox.maxPoint)], seen = [look()]
  for (const q of s.sketchPoints.toArray().filter((q) => Math.abs(q.geometry.x - 95) < 1e-6)) q.move(vector(1, 0, 0)); design.computeAll(); return [...seen, look()]
})
return out
