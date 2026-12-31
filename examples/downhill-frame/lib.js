// What the scripts of this design share: outlines of arcs that run smoothly into each other, and
// turned parts that need not lie along an axis of the component they are in.
const { NewBodyFeatureOperation: NEW, JoinFeatureOperation: JOIN, CutFeatureOperation: CUT } = adsk.fusion.FeatureOperations
export { NEW, JOIN, CUT }

/** The part of this name, which `parts.js` has made. */
export const part = (name) => design.allComponents.itemByName(name)

export const sketchOn = (part, plane, name) => {
  const sketch = part.sketches.add(plane)
  sketch.name = name
  return sketch
}

/** The heading with which arcs through these points, an odd number of them, close without a corner. */
const closing = (points) => {
  let heading = 0
  points.forEach(([x, y], i) => {
    const [u, v] = points[(i + 1) % points.length]
    heading = 2 * Math.atan2(v - y, u - x) - heading
  })
  const first = Math.atan2(points[1][1] - points[0][1], points[1][0] - points[0][0])
  return Math.cos(heading / 2 - first) < 0 ? heading / 2 + Math.PI : heading / 2
}

/** Where two arcs meet that lead smoothly from `a`, heading `from`, to `b`, heading `to`. */
const meeting = (a, from, b, to) => {
  const [c1, s1, c2, s2] = [Math.cos(from), Math.sin(from), Math.cos(to), Math.sin(to)]
  const [u, v] = [b[0] - a[0], b[1] - a[1]]
  const on = u * (c1 + c2) + v * (s1 + s2), k = 2 * (1 - c1 * c2 - s1 * s2)
  const d = (Math.sqrt(on * on + k * (u * u + v * v)) - on) / k
  return [(a[0] + b[0] + d * (c1 - c2)) / 2, (a[1] + b[1] + d * (s1 - s2)) / 2]
}

/**
 * Arcs through `points` (in mm), each going on in the direction in which the one before it ended.
 * `heading`, in degrees, is the direction it sets off in; without one the arcs close into a loop. With
 * one and `close`, two more arcs bring it back to where it began.
 * `before` and `after` are how far it goes straight on at its two ends, which a fillet needs to end on
 * a slanted face.
 */
export const flow = (sketch, points, { heading, before = 0, after = 0, close = false } = {}) => {
  const loop = heading === undefined || close
  const begin = heading === undefined ? closing(points) : deg(heading)
  let along = begin
  const { sketchArcs: arcs, sketchLines: lines } = sketch.sketchCurves
  const drawn = []
  let last = null, first = null
  // Which end of an arc is which depends on the way round, so its end is found by where it is.
  const add = (curve, [u, v]) => {
    const off = (p) => Math.hypot(p.geometry.x - mm(u), p.geometry.y - mm(v))
    const [end, start] = [curve.startSketchPoint, curve.endSketchPoint].sort((a, b) => off(a) - off(b))
    last = end
    first ??= start
    drawn.push(curve)
  }
  const further = ([x, y], far) => [x + far * Math.cos(along), y + far * Math.sin(along)]
  const at = ([x, y]) => point(mm(x), mm(y), 0)
  if (before > 0) add(lines.addByTwoPoints(at(further(points[0], -before)), at(points[0])), points[0])
  const stops = loop ? [...points, points[0]] : points
  for (let i = 0; i + 1 < stops.length; i++) {
    if (close && i + 2 === stops.length && stops.length === points.length + 1) stops.splice(-1, 0, meeting(stops[i], along, stops[i + 1], begin))
    const [[x, y], [u, v]] = [stops[i], stops[i + 1]]
    const chord = Math.atan2(v - y, u - x), length = Math.hypot(u - x, v - y)
    const turn = Math.atan2(Math.sin(chord - along), Math.cos(chord - along)) // half of what the arc turns
    const bulge = (length / 2) * Math.tan(turn / 2)
    const middle = [(x + u) / 2 + bulge * Math.sin(chord), (y + v) / 2 - bulge * Math.cos(chord)]
    const start = last ?? at([x, y]), end = loop && i + 2 === stops.length ? first : at([u, v])
    add(Math.abs(turn) < 1e-9 ? lines.addByTwoPoints(start, end) : arcs.addByThreePoints(start, at(middle), end), [u, v])
    along = chord + turn
  }
  if (after > 0) {
    const end = further(points.at(-1), after)
    add(lines.addByTwoPoints(last, at(end)), end)
  }
  return { curves: drawn, first, last }
}

/** Straight lines through `points` (in mm), from the sketch point `from` to `to` if they are given. */
export const straight = (sketch, points, { from, to } = {}) => {
  const lines = sketch.sketchCurves.sketchLines, drawn = []
  const stops = [from, ...points.map(([x, y]) => point(mm(x), mm(y), 0)), to].filter((p) => p !== undefined)
  let last = stops[0]
  for (const next of stops.slice(1)) {
    drawn.push(lines.addByTwoPoints(last, next))
    last = drawn.at(-1).endSketchPoint
  }
  return drawn
}

export const polygon = (sketch, points) => {
  const drawn = straight(sketch, points)
  drawn.push(sketch.sketchCurves.sketchLines.addByTwoPoints(drawn.at(-1).endSketchPoint, drawn[0].startSketchPoint))
  return drawn
}

export const circle = (sketch, [x, y], radius) =>
  sketch.sketchCurves.sketchCircles.addByCenterRadius(point(mm(x), mm(y), 0), mm(radius))

export const largest = (sketch) =>
  sketch.profiles.toArray().sort((a, b) => b.areaProperties().area - a.areaProperties().area)[0]

const run = (part, name, profile, operation, bodies, extent) => {
  const extrudes = part.features.extrudeFeatures
  const input = extrudes.createInput(profile, operation)
  extent(input)
  if (bodies !== undefined) input.participantBodies = bodies
  const feature = extrudes.add(input)
  feature.name = name
  return feature
}

/** As far to one side of the sketch as to the other; `width` is all of it. */
export const both = (part, name, profile, width, operation, bodies) =>
  run(part, name, profile, operation, bodies, (input) => input.setSymmetricExtent(value(width), true))

/** From `from` to `to` mm along the sketch's normal. */
export const between = (part, name, draw, from, to, operation, bodies, plane = part.xYConstructionPlane) => {
  const input = part.constructionPlanes.createInput()
  input.setByOffset(plane, value(`${from} mm`))
  const start = part.constructionPlanes.add(input)
  start.name = name
  const sketch = sketchOn(part, start, name)
  draw(sketch)
  return run(part, name, collection(sketch.profiles.toArray()), operation, bodies,
    (input) => input.setDistanceExtent(false, value(`${to - from} mm`)))
}

/**
 * Turns the outline [radius, along], in mm, about the axis through `at` in the direction `way`; both
 * are in the sketch's own coordinates. A point [radius, along, r, a] is reached by an arc through [r, a].
 */
export const turned = (part, name, sketch, outline, at, way, operation, bodies) => {
  const size = Math.hypot(...way), [c, s] = way.map((v) => v / size)
  const place = ([r, t]) => [at[0] + t * c - r * s, at[1] + t * s + r * c]
  const ts = outline.map(([, t]) => t)
  const axis = straight(sketch, [[0, Math.min(...ts) - 10], [0, Math.max(...ts) + 10]].map(place))[0]
  axis.isConstruction = true
  const drawn = sketch.sketchCurves, put = (p) => point(mm(p[0]), mm(p[1]), 0)
  let last = null, first = null
  outline.forEach((p, i) => {
    const [, , ...through] = outline[(i + 1) % outline.length], next = place(outline[(i + 1) % outline.length])
    const start = last ?? put(place(p)), end = i + 1 === outline.length ? first : put(next)
    if (through.length === 0) {
      const line = drawn.sketchLines.addByTwoPoints(start, end)
      first ??= line.startSketchPoint
      last = line.endSketchPoint
    } else {
      const arc = drawn.sketchArcs.addByThreePoints(start, put(place(through)), end)
      const off = ({ geometry: g }) => Math.hypot(g.x - mm(next[0]), g.y - mm(next[1]))
      const [far, near] = [arc.startSketchPoint, arc.endSketchPoint].sort((a, b) => off(b) - off(a))
      first ??= far
      last = near
    }
  })
  const revolves = part.features.revolveFeatures
  const input = revolves.createInput(largest(sketch), axis, operation)
  input.setAngleExtent(false, value("360 deg"))
  if (bodies !== undefined) input.participantBodies = bodies
  const feature = revolves.add(input)
  feature.name = name
  return feature
}

/**
 * A turned part whose axis runs from side to side through `at`, `shape` being [radius, distance from the
 * middle of the bike]. `across` turns such a distance, at x, into the component's own x and z.
 */
export const pin = (part, name, [x, y], shape, operation, bodies, across = (u, w) => [u, w]) => {
  const ground = part.xZConstructionPlane, input = part.constructionPlanes.createInput()
  input.setByOffset(ground, value(`${Math.sign(ground.geometry.normal.y) * y} mm`))
  const plane = part.constructionPlanes.add(input)
  plane.name = name
  const sketch = sketchOn(part, plane, name)
  const flat = (z) => {
    const [u, w] = across(x, z), p = sketch.modelToSketchSpace(point(mm(u), mm(y), mm(w)))
    return [p.x * 10, p.y * 10]
  }
  const [near, far] = [flat(0), flat(1)]
  return turned(part, name, sketch, shape, near, [far[0] - near[0], far[1] - near[1]], operation, bodies)
}

/**
 * The middle of a tube that runs from corner to corner and is bent round the inner ones by `radii`:
 * [x, y, heading in degrees] at its two ends and where each bend begins and ends.
 */
export const course = (corners, radii) => {
  const heading = ([x, y], [u, v]) => Math.atan2(v - y, u - x)
  const on = ([x, y], h, far) => [x + far * Math.cos(h), y + far * Math.sin(h), (h * 180) / Math.PI]
  const stops = [on(corners[0], heading(corners[0], corners[1]), 0)]
  corners.slice(1, -1).forEach((corner, i) => {
    const [h, k] = [heading(corners[i], corner), heading(corner, corners[i + 2])]
    const far = radii[i] * Math.abs(Math.tan((k - h) / 2))
    stops.push(on(corner, h, -far), on(corner, k, far))
  })
  return [...stops, on(corners.at(-1), heading(corners.at(-2), corners.at(-1)), 0)]
}

/** The places `off` mm to the left of a course, which bend where it bends. */
export const beside = (stops, off) =>
  stops.map(([x, y, h]) => [x - off * Math.sin(deg(h)), y + off * Math.cos(deg(h))])

/** A round bar along a course: its first straight is turned, and from the end of that a circle follows the rest. */
export const bent = (part, name, stops, radius) => {
  const [[x, y, heading], [u, v]] = stops
  const body = turned(part, `${name} top`, sketchOn(part, part.xYConstructionPlane, `${name} top`),
    tube(0, radius, 0, Math.hypot(u - x, v - y)), [x, y], [u - x, v - y], NEW).bodies.item(0)
  const path = sketchOn(part, part.xYConstructionPlane, `${name} path`)
  const { curves } = flow(path, stops.slice(1), { heading })
  const end = body.faces.toArray().find((f) => f.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType
    && Math.hypot(f.centroid.x - mm(u), f.centroid.y - mm(v)) < 1e-6)
  const section = part.sketches.addWithoutEdges(end)
  section.name = `${name} section`
  section.sketchCurves.sketchCircles.addByCenterRadius(section.modelToSketchSpace(point(mm(u), mm(v), 0)), mm(radius))
  const sweeps = part.features.sweepFeatures
  const input = sweeps.createInput(section.profiles.item(0), part.features.createPath(curves[0], true), JOIN)
  input.participantBodies = [body]
  sweeps.add(input).name = name
  return body
}

/** The outline of a tube, or of a rod if `inner` is 0. */
export const tube = (inner, outer, from, to) => [[inner, from], [outer, from], [outer, to], [inner, to]]

/** Draws two circles and the lines that touch both: a link seen from the side. */
export const link = (sketch, [a, ra], [b, rb]) => {
  const d = Math.hypot(b[0] - a[0], b[1] - a[1]), along = Math.atan2(b[1] - a[1], b[0] - a[0])
  const lean = Math.acos((ra - rb) / d)
  const on = (c, r, angle) => point(mm(c[0] + r * Math.cos(angle)), mm(c[1] + r * Math.sin(angle)), 0)
  const { sketchLines: lines, sketchArcs: arcs } = sketch.sketchCurves
  const up = lines.addByTwoPoints(on(a, ra, along + lean), on(b, rb, along + lean))
  const down = lines.addByTwoPoints(on(b, rb, along - lean), on(a, ra, along - lean))
  arcs.addByThreePoints(up.endSketchPoint, on(b, rb, along), down.startSketchPoint)
  arcs.addByThreePoints(down.endSketchPoint, on(a, ra, along + Math.PI), up.startSketchPoint)
}

/** Those edges of the body that run along one of the curves, on whichever side of the body. */
export const along = (body, curves) => {
  const shapes = curves.map((c) => ({ g: c.geometry, a: c.startSketchPoint.geometry, b: c.endSketchPoint.geometry }))
  const on = (p) => shapes.some(({ g, a, b }) => {
    if (g.curveType === adsk.core.Curve3DTypes.Arc3DCurveType) return Math.abs(Math.hypot(p.x - g.center.x, p.y - g.center.y) - g.radius) < 1e-5
    const [x, y, u, v] = [b.x - a.x, b.y - a.y, p.x - a.x, p.y - a.y], t = (x * u + y * v) / (x * x + y * y)
    return Math.abs(x * v - y * u) / Math.hypot(x, y) < 1e-5 && t > 0 && t < 1
  })
  return body.edges.toArray().filter((e) =>
    e.startVertex !== null && Math.abs(e.startVertex.geometry.z - e.endVertex.geometry.z) < 1e-6 && on(e.pointOnEdge))
}

export const round = (part, name, edges, radius) => {
  const fillets = part.features.filletFeatures, input = fillets.createInput()
  input.edgeSetInputs.addConstantRadiusEdgeSet(collection(edges), value(radius), true)
  const feature = fillets.add(input)
  feature.name = name
  return feature
}

/** How far the frame's component leans, in degrees: the head tube runs along its own Y. */
export const lean = 12

/** An arm of the swingarm turns outwards by `degrees`; its outer face is `face` mm out at the main pivot. */
export const spread = { degrees: 3.25, face: 47.5 }

/** Where the axes that run across the bike are, seen from the side, in mm. */
export const AT = {
  bottomBracket: [89.5, -254],
  mainPivot: [63, -172.5],
  shockTop: [97, -111],
  shockBottom: [230, -279],
  rockerFront: [91, -298],
  rockerMiddle: [158, -321.5],
  linkTop: [144, -273.6],
  axle: [559.5, -260.5],
  crossTube: [165, -136],
  brakeUpper: [575.9, -182.1],
  brakeLower: [591.9, -230.1],
}
