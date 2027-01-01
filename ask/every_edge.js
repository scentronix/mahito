// Where each edge begins and ends of bodies that wind. Run it after parity/lib.js. Of each body, for every edge: what it is, where it begins > where
// it ends, and of a round one its centre, radius and normal.
const TYPE = Object.fromEntries(["Line3D", "Arc3D", "Circle3D", "NurbsCurve3D"].map((n) => [C.Curve3DTypes[n + "CurveType"], n.replace("3D", "")]))
const places = (p) => [p.x, p.y, p.z].map((n) => Math.round(n * 1000) / 1000 + 0).join(" "), out = {}
const every = (b) => b.edges.toArray().map((e) => {
  const g = e.geometry, kind = g === null ? "null" : TYPE[g.curveType] ?? "other", round = kind === "Arc" || kind === "Circle"
  return `${kind} ${places(e.startVertex.geometry)} > ${places(e.endVertex.geometry)}${round ? ` o ${places(g.center)} r ${Math.round(g.radius * 1000) / 1000} n ${places(g.normal)}` : ""}` }).sort()
const note = (name, b) => { out[name] = every(b) }
// A plate with a round corner, a bore about the path, a hole beside that, and a slot that goes round the path.
const plate = (s, x) => {
  const at = (px, py) => s.modelToSketchSpace(point(x + px, py, s.origin.z)), lines = s.sketchCurves.sketchLines
  const arc = turning(s, at(0.7, 0.7), at(1, 0.7), s.xDirection.crossProduct(s.yDirection).z > 0 ? Math.PI / 2 : -Math.PI / 2), ends = [arc.startSketchPoint, arc.endSketchPoint]
  const [first, last] = ends[0].worldGeometry.x > ends[1].worldGeometry.x ? ends : ends.reverse()
  const a = lines.addByTwoPoints(last, at(-1, 1)), b = lines.addByTwoPoints(a.endSketchPoint, at(-1, -1)), c = lines.addByTwoPoints(b.endSketchPoint, at(1, -1)); lines.addByTwoPoints(c.endSketchPoint, first)
  const ring = (px, r) => s.sketchCurves.sketchCircles.addByCenterRadius(at(px, 0), r); ring(0, 0.3); ring(-0.7, 0.15)
  const one = turning(s, at(0, 0), at(0.6, 0), 1), two = turning(s, at(0, 0), at(0.8, 0), 1); line(s, one.startSketchPoint, two.startSketchPoint); line(s, one.endSketchPoint, two.endSketchPoint)
  return s.profiles.toArray().find((p) => p.profileLoops.count === 4) }
const under = (x, z) => { const s = layer(z); rect(s, x - 1, 4, x + 1, 6); return root.sketches.addWithoutEdges(flat(extrude(prof(s), "5 mm").bodies.item(0), "z", false)) }
const turned = (name, s, x, heights, angle = 20) => note(name, twist(plate(s, x), spindle(x, ...heights), angle).bodies.item(0))
turned("up from its start", layer(0), 0, [0, 2]); turned("up", layer(0.7), 4, [0, 2]); turned("down", layer(1.3), 8, [2, 0]); turned("down from its start", layer(2), 12, [2, 0])
turned("up, drawn from below", under(16, 0.7), 16, [0, 2]); turned("down, drawn from below", under(20, 1.3), 20, [2, 0]); turned("up, left", layer(0.7), 24, [0, 2], -20)
note("extruded", extrude(plate(sketch(), 28), "20 mm").bodies.item(0)); const sweeps = root.features.sweepFeatures; note("swept", sweeps.add(sweeps.createInput(plate(layer(0.7), 32), spindle(32, 0, 2), NEW)).bodies.item(0))
const bar = (x, z, op, heights, right = 0.3) => { const b = rod(x, 0, 1, "20 mm").bodies.item(0); twist(rectAt(z, right, 0.3, x + 1), spindle(x, ...heights), 60, op); return b }
note("cut", bar(36, 0, CUT, [0, 2])); note("cut from the middle", bar(40, 0.7, CUT, [0, 2])); note("cut down", bar(44, 2, CUT, [2, 0])); note("join", bar(48, 0, JOIN, [0, 2])); note("join from the middle", bar(52, 0.7, JOIN, [0, 2]))
const shaft = (x, long, right = true, ...part) => { const b = rod(x, 0, 0.5, long).bodies.item(0); wound(barrel(b, 0.5), screw("M10x1.5", "6g", false, right), part[0], part[1], false, right); return b }
const wound = (face, info, length, offset, low, right) => { const list = root.features.threadFeatures, i = list.createInput(collection([face]), info); i.isModeled = true; i.isRightHanded = right
  if (length) { i.isFullLength = false; i.threadLength = value(length); i.threadOffset = value(offset) } return list.add(i) }
note("thread", shaft(56, "10 mm")); note("thread down", shaft(58, "-10 mm")); note("left thread", shaft(60, "10 mm", false)); note("part of a thread", shaft(62, "10 mm", true, "5 mm", "2 mm"))
const s = sketch(); rect(s, 64, -1, 66, 1); const block = extrude(prof(s), "10 mm").bodies.item(0), on = root.sketches.addWithoutEdges(flat(block, "z", true)), holes = root.features.holeFeatures
note("block", block)
const h = holes.createSimpleInput(value("8 mm")); h.setPositionBySketchPoint(on.sketchPoints.add(on.modelToSketchSpace(point(65, 0, 1)))); h.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
h.setToTappedHole(screw("M10x1.5", "6H", true)); h.isFullLength = true; h.isModeled = true; holes.add(h); note("hole", block)
return out
