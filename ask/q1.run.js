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
// Questions about holes without a sketch. Put parity/lib.js in front. Makes everything in one component, far apart.
const holes = root.features.holeFeatures, D = (x) => value(`${x} mm`), out = {}
const ask = (name, f) => { try { out[name] = f() } catch (e) { out[name] = `FAILED: ${e.message ?? e}` } }
const r = (x) => Math.round(x * 1e8) / 1e8, xyz = (p) => p && [r(p.x), r(p.y), r(p.z)], safe = (f) => { try { return f() } catch (e) { return `FAILED: ${e.message ?? e}` } }
const near = (b, x, y, z) => b.edges.toArray().reduce((p, q) => { const far = (e) => e.pointOnEdge.distanceTo(point(x, y, z)); return far(q) < far(p) ? q : p })
const walls = (h) => h.faces.toArray().filter((f) => f.geometry.surfaceType !== C.SurfaceTypes.PlaneSurfaceType).map((f) => { const g = f.geometry, a = g.axis; const k = a.x * g.origin.x + a.y * g.origin.y + a.z * g.origin.z; return [f.geometry.objectType.split("::").at(-1), [r(g.origin.x - k * a.x), r(g.origin.y - k * a.y), r(g.origin.z - k * a.z)], xyz(a)] })
const state = (h) => [h.healthState, safe(() => h.errorOrWarningMessage)]
const own = (h) => design.allParameters.toArray().filter((p) => safe(() => p.createdBy.name) === h.name).map((p) => [Number(p.name.slice(1)), p.role]).sort((a, b) => a[0] - b[0])
const plate = (x, h = "10 mm") => { const s = sketch(); rect(s, x, 0, x + 5, 4); const f = extrude(prof(s), h); return { s, f, b: f.bodies.item(0), top: () => flat(f.bodies.item(0), "z", true) } }
const wider = (p, x, by) => { for (const q of p.s.sketchPoints.toArray()) if (Math.abs(q.geometry.x - x) < 1e-6) { q.move(vector(by, 0, 0)); break } }
const add = (input, set) => { set(input); return holes.add(input) }
const beside = (p, x) => (i) => i.setPositionByPlaneAndOffsets(p.top(), point(x + 1, 1, 1), near(p.b, x, 2, 1), D(12), near(p.b, x + 2.5, 0, 1), D(8))
// 1. The order of the numbers, with a head and with a thread.
ask("numbers", () => {
  const p = plate(0), q = plate(6), t = plate(12)
  const bore = add(holes.createCounterboreInput(D(4), D(8), D(3)), (i) => { i.setDistanceExtent(D(8)); beside(p, 0)(i) })
  const sink = add(holes.createCountersinkInput(D(4), D(8), value("90 deg")), (i) => { i.setDistanceExtent(D(8)); beside(q, 6)(i) })
  const tapped = safe(() => { const i = holes.createSimpleInput(D(5)); i.setDistanceExtent(D(8)); beside(t, 12)(i); i.setToTappedHole(screw("M6x1", "6H", true)); return own(holes.add(i)) })
  return { bore: own(bore), sink: own(sink), tapped }
})
// 2. What the place reads once the face has grown: at the end, and rolled back to just after the hole.
ask("reads", () => {
  const p = plate(20), i = holes.createSimpleInput(D(3)); i.setDistanceExtent(D(5)); i.setPositionByPoint(p.top(), point(24, 3, 1))
  const h = holes.add(i), q = plate(30), j = holes.createSimpleInput(D(3)); j.setDistanceExtent(D(5)); j.setPositionByPlaneAndOffsets(q.top(), point(31, 1.3, 1), near(q.b, 30, 2, 1), D(12))
  const g = holes.add(j), look = () => [xyz(h.position), safe(() => xyz(h.holePositionDefinition.point)), walls(h), xyz(g.position), walls(g)], seen = [look()]
  wider(p, 25, 1); wider(q, 35, 1); seen.push(look())
  safe(() => g.timelineObject.rollTo(false)); seen.push(safe(look)); design.timeline.moveToEnd(); return seen
})
// 3. An edge that goes past the hint: which side is the hole on?
ask("passes", () => {
  const s = sketch(); rect(s, 40, 0, 45, 4); const b = extrude(prof(s), "10 mm").bodies.item(0), i = holes.createSimpleInput(D(3)); i.setDistanceExtent(D(5))
  i.setPositionByPlaneAndOffsets(flat(b, "z", true), point(40.3, 1, 1), near(b, 40, 2, 1), D(12), near(b, 42.5, 0, 1), D(8)); const h = holes.add(i), seen = [walls(h)]
  for (const q of s.sketchPoints.toArray()) if (Math.abs(q.geometry.x - 40) < 1e-6) { q.move(vector(2, 0, 0)); break }
  return [...seen, walls(h), state(h), xyz(h.position)]
})
// 4. A notch from before the hole is deleted, so the middle of the face changes: does the hole move?
ask("notch", () => {
  const p = plate(50), cut = box(54, 0, 56, 4, "20 mm", CUT), i = holes.createSimpleInput(D(3)); i.setDistanceExtent(D(5)); i.setPositionByPoint(p.top(), point(51, 1, 1))
  const h = holes.add(i), seen = [walls(h)]; cut.deleteMe(); return [...seen, walls(h), state(h)]
})
// 5. A point on a construction plane that tilts, and on one that moves.
ask("tilts", () => {
  const hinge = line(sketch(), point(60, 0, 0), point(60, 4, 0)), i = root.constructionPlanes.createInput(); i.setByAngle(hinge, value("0 deg"), XY); const plane = root.constructionPlanes.add(i), p = plate(60)
  const go = (way) => safe(() => { const j = holes.createSimpleInput(D(3)); j.setDistanceExtent(D(5)); j.setPositionByPoint(plane, point(62, 1, 0)); j.isDefaultDirection = way; return holes.add(j) })
  const first = go(true), k = typeof first === "string" ? go(false) : first
  if (typeof k === "string") return [first, k]
  const seen = [k === first, walls(k)]; plane.definition.angle.expression = "10 deg"; return [...seen, walls(k), state(k), xyz(k.position)]
})
// 6. Up to a face that is not under the whole hole: a step half under it.
ask("step", () => {
  const p = plate(70, "20 mm"); box(70, 0, 72, 4, "5 mm", CUT); const step = p.b.faces.toArray().find((f) => isPlane(f) && Math.abs(f.centroid.z - 0.5) < 1e-6)
  const i = holes.createSimpleInput(D(6)); i.setPositionByPoint(p.top(), point(72, 2, 2)); i.setOneSideToExtent(step, false); const h = holes.add(i)
  return [state(h), r(p.b.volume), measureBody(p.b).faces]
})
// 7. Heads and threads on a hole that stops at the bottom, or at a plane that slants.
ask("heads", () => {
  const made = (x, input, set = () => {}) => safe(() => { const p = plate(x); input.setPositionByPoint(p.top(), point(x + 2, 2, 1)); input.setOneSideToExtent(flat(p.b, "z", false), false); set(input); const h = holes.add(input); return [r(p.b.volume), own(h), measureBody(p.b).faces] })
  return [made(80, holes.createCounterboreInput(D(4), D(8), D(3))), made(86, holes.createSimpleInput(D(5)), (i) => i.setToTappedHole(screw("M6x1", "6H", true)))]
})
// 8. A pattern of a hole that stops at a face: the copies lie over a step, so that they would stop elsewhere.
ask("pattern", () => {
  const p = plate(100, "20 mm"), low = box(103, 0, 105, 4, "-5 mm", JOIN), i = holes.createSimpleInput(D(4)); i.setPositionByPoint(p.top(), point(101, 2, 2)); i.setOneSideToExtent(flat(p.b, "z", false), false)
  const h = holes.add(i), rows = root.features.rectangularPatternFeatures, k = rows.createInput(collection([h]), root.xConstructionAxis, value("2"), value("30 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
  k.setDirectionTwo(root.yConstructionAxis, value("1"), value("0 mm")); const before = r(p.b.volume), f = rows.add(k); return [before, r(p.b.volume), state(f), measureBody(p.b).faces, measureBody(p.b).min]
})
// 9. A hole at a sketch point that goes the other way.
ask("turned", () => {
  const p = plate(110), s = sketch(), i = holes.createSimpleInput(D(4)); i.setPositionBySketchPoint(s.sketchPoints.add(point(112, 2, 0))); i.setDistanceExtent(D(5)); i.isDefaultDirection = false
  const h = holes.add(i); return [r(p.b.volume), h.isDefaultDirection, state(h)]
})
// 10. A face that is widest at an arc: does a hole go by the same middle as a joint does?
ask("round", () => {
  const s = sketch(), low = line(s, point(130, 0, 0), point(134, 0, 0)), bow = s.sketchCurves.sketchArcs.addByThreePoints(low.endSketchPoint, point(132, 2, 0), low.startSketchPoint), b = extrude(prof(s), "10 mm").bodies.item(0)
  const i = holes.createSimpleInput(D(3)); i.setDistanceExtent(D(5)); i.setPositionByPoint(flat(b, "z", true), point(132, 0.6, 1)); const h = holes.add(i), seen = [walls(h)]
  bow.endSketchPoint.move(vector(0, 0.5, 0)); seen.push(walls(h), measureBody(b).min, measureBody(b).max)
  const g = bow.geometry; return [...seen, xyz(g.center), r(g.radius), [xyz(low.geometry.startPoint), xyz(low.geometry.endPoint)], state(h)]
})
return out
