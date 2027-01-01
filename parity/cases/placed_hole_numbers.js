// Which dimensions a hole without a sketch has, in Fusion's order, and what its place reads.
const holes = root.features.holeFeatures, plate = box(0, 0, 5, 4, "10 mm").bodies.item(0), top = () => flat(plate, "z", true)
const edgeAt = (x, y) => plate.edges.toArray().reduce((p, q) => { const far = (e) => e.pointOnEdge.distanceTo(point(x, y, 1)); return far(q) < far(p) ? q : p })
const own = (h) => {
  const all = design.allParameters.toArray().filter((p) => p.createdBy && p.createdBy.name === h.name), first = Math.min(...all.map((p) => Number(p.name.slice(1))))
  return all.map((p) => [Number(p.name.slice(1)) - first, p.role, p.value]).sort((x, y) => x[0] - y[0])
}
const put = (set, depth = "5 mm") => { const i = holes.createSimpleInput(value("3 mm")); if (depth) i.setDistanceExtent(value(depth)); set(i); return holes.add(i) }
const kind = (h) => h.holePositionDefinition.objectType.split("::").at(-1), says = (f) => { try { f(); return true } catch { return false } }
const one = put((i) => i.setPositionByPlaneAndOffsets(top(), point(1, 1, 1), edgeAt(0, 2), value("12 mm")))
const two = put((i) => i.setPositionByPlaneAndOffsets(top(), point(4, 3, 1), edgeAt(5, 2), value("9 mm"), edgeAt(2.5, 4), value("7 mm")))
const mid = put((i) => { i.tipAngle = value("180 deg"); i.setPositionOnEdge(top(), edgeAt(2.5, 0), F.HoleEdgePositions.EdgeMidPointPosition) })
const at = put((i) => i.setPositionByPoint(top(), point(2.5, 2, 1)))
const to = put((i) => { i.setPositionByPoint(top(), point(1, 3, 1)); i.setOneSideToExtent(flat(plate, "z", false), false) }, null)
return [[one, two, mid, at, to].map((h) => [kind(h), own(h)]), says(() => one.holePositionDefinition.edgeTwo.length), says(() => two.holePositionDefinition.edgeTwo.length), measure()]
