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
// Questions about moved, copied, split and scaled bodies. Put parity/lib.js in front.
const T = root.features, mm = (x) => value(`${x} mm`), out = {}
const ask = (name, f) => { try { out[name] = f() } catch (e) { out[name] = `FAILED: ${e.message ?? e}` } }
const safe = (f) => { try { return f() } catch (e) { return `FAILED: ${e.message ?? e}` } }
const r = (x) => Math.round(x * 1e6) / 1e6 + 0, xyz = (p) => [r(p.x), r(p.y), r(p.z)]
const edges = (b) => b.edges.toArray().map((e) => { const g = e.geometry, kind = CURVE[g.curveType]; return [kind, xyz(e.startVertex.geometry), xyz(e.endVertex.geometry), ...(kind === "Line3D" ? [] : [xyz(g.center), xyz(g.normal), r(e.length)])] })
const names = () => root.bRepBodies.toArray().map((b) => [b.name, r(b.volume), xyz(b.physicalProperties.centerOfMass)])
const state = (f) => [f.name, f.healthState, safe(() => f.errorOrWarningMessage)]
const plane = (base, x) => { const i = root.constructionPlanes.createInput(); i.setByOffset(base, mm(x)); return root.constructionPlanes.add(i) }
const slab = (x, y, a = 5, b = 2) => box(x, y, x + a, y + b, "10 mm").bodies.item(0), top = (b) => flat(b, "z", true), wall = (b, k) => barrel(b, k)
const divide = (faces, tool) => T.splitFaceFeatures.add(T.splitFaceFeatures.createInput(collection([faces].flat()), tool, true))
const split = (b, tool) => T.splitBodyFeatures.add(T.splitBodyFeatures.createInput(b, tool, true))
const move = (b, set) => { const i = T.moveFeatures.createInput2(collection([b].flat())); set(i); return T.moveFeatures.add(i) }, right = (b, x) => move(b, (i) => i.defineAsTranslateXYZ(mm(x), mm(0), mm(0), true))
const cut = (x, y, k, only) => { const s = sketch(); circle(s, x, y, k); const i = T.extrudeFeatures.createInput(prof(s), CUT); i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); if (only) i.participantBodies = only; return T.extrudeFeatures.add(i) }
// 1. Which way the edges run that a divided face has, and where round ones begin.
ask("divided by a plane", () => { const b = slab(0, 0); divide(top(b), plane(YZ, 30)); return edges(b) })
ask("divided the other way round", () => { const b = slab(0, 3); divide(top(b), flat(slab(3, 6), "x", false)); return edges(b) })
ask("divided by a line", () => { const b = slab(10, 0); divide(top(b), line(sketch(), point(12, 0, 0), point(13, 2, 0))); return edges(b) })
ask("divided by a circle", () => { const b = slab(10, 3); divide(top(b), circle(sketch(), 12, 4, 0.5)); return edges(b) })
ask("all divided", () => { const b = slab(10, 6); divide(b.faces.toArray(), plane(YZ, 130)); return edges(b) })
ask("a round side divided across", () => { const b = rod(20, 0, 1, "30 mm").bodies.item(0); divide(wall(b, 1), plane(XY, 10)); return edges(b) })
ask("a round side divided along", () => { const b = rod(20, 4, 1, "30 mm").bodies.item(0); divide(wall(b, 1), plane(YZ, 205)); return edges(b) })
ask("a bore divided along", () => { const b = slab(25, 0, 4, 4); cut(27, 2, 1, [b]); divide(wall(b, 1), plane(YZ, 275)); return edges(b) })
ask("through the rim of a drilled hole", () => { const b = slab(25, 5, 4, 4), i = T.holeFeatures.createSimpleInput(mm(10)); i.setPositionByPoint(top(b), point(27, 7, 1)); i.setDistanceExtent(mm(5)); T.holeFeatures.add(i); divide(top(b), plane(YZ, 272)); return edges(b) })
// 2. Does a round body cut in two still have the point where its circles began?
ask("a rod split along", () => { const b = rod(20, 8, 1, "30 mm").bodies.item(0), f = split(b, plane(YZ, 205)); return f.bodies.toArray().map(edges) })
// 3. What a copy has of its original, and the order of copies.
ask("edges of a copy", () => { const b = slab(30, 0); cut(32, 1, 0.3, [b]); const c = T.copyPasteBodies.add(b).bodies.item(0); return [edges(b), edges(c)] })
ask("order of copies", () => { const a = slab(30, 3), b = slab(30, 6), made = (...all) => T.copyPasteBodies.add(collection(all)).bodies.toArray().map((x) => [x.name, xyz(x.physicalProperties.centerOfMass)]); return [[a.name, b.name], made(a, b), made(b, a), names().slice(-6)] })
// 4. What is repeated of a body, and of what made it, once it was moved.
ask("patterns after a move", () => {
  const b = slab(40, 0, 1, 1), maker = T.extrudeFeatures.item(T.extrudeFeatures.count - 1); right(b, 20)
  const rows = T.rectangularPatternFeatures, row = (what) => safe(() => { const f = rows.add(rows.createInput(collection([what]), root.yConstructionAxis, value("2"), mm(30), F.PatternDistanceType.SpacingPatternDistanceType)); const now = [state(f), f.bodies.toArray().map((x) => xyz(x.physicalProperties.centerOfMass))]; f.deleteMe(); return now })
  return [row(b), row(maker)]
})
// 5. A thread on a body that is scaled.
ask("a scaled thread", () => {
  const b = rod(50, 0, 0.4, "20 mm").bodies.item(0), t = thread(wall(b, 0.4), screw("M8x1.25", "6g", false)), f = T.scaleFeatures.add(T.scaleFeatures.createInput(collection([b]), root.originConstructionPoint, value("1.5")))
  return [state(f), state(t), t.threadInfo.threadDesignation, b.faces.toArray().map((x) => r(x.geometry.radius ?? 0))]
})
// 6. What goes along when a body is deleted that something else stands on too.
const timeline = () => Array.from({ length: design.timeline.count }, (_, i) => design.timeline.item(i)).slice(-7).map((t) => [safe(() => t.entity.name), safe(() => t.healthState)])
ask("deleted with a cut through two", () => { const a = slab(60, 0), b = slab(60, 2.5); const s = sketch(); rect(s, 62, 1, 63, 3); const i = T.extrudeFeatures.createInput(prof(s), CUT); i.setDistanceExtent(false, mm(10)); i.participantBodies = [a, b]; T.extrudeFeatures.add(i); return [safe(() => a.deleteMe()), timeline(), names().slice(-2)] })
ask("deleted with a sketch on it", () => { const a = slab(60, 6), s = sketch(top(a)); circle(s, 0, 0, 0.2); extrude(smallest(s), "5 mm", NEW); return [safe(() => a.deleteMe()), timeline(), names().slice(-2)] })
ask("deleted with a copy of it", () => { const a = slab(60, 9); T.copyPasteBodies.add(a); return [safe(() => a.deleteMe()), timeline(), names().slice(-2)] })
return out
