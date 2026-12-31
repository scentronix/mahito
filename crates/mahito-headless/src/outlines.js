// A sketch with one to three outlines of blocks, and things that hang on them. The faces turn over, change size and are
// divided, in any order. It has to be the same whenever the blocks are, and nothing may come loose of its edge.
let seed = SEED
const rnd = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648 }
const pick = (list) => list[Math.floor(rnd() * list.length)], often = (part) => rnd() < part, R = (v) => Math.round(v * 1e5) / 1e5 + 0
const V = (name, mm) => design.userParameters.add(name, value(mm), "mm", ""), at = (p) => [p.worldGeometry.x, p.worldGeometry.y].map(R)
const drawn = (x0, y0, w, h) => {
  // Its width can change.
  const s = sketch(), P = [point(x0, y0, 0), point(x0 + w, y0, 0), point(x0 + w, y0 + h, 0), point(x0, y0 + h, 0)], a = line(s, P[0], P[1]), b = line(s, a.endSketchPoint, P[2]), c = line(s, b.endSketchPoint, P[3]), d = line(s, c.endSketchPoint, a.startSketchPoint), G = s.geometricConstraints
  a.startSketchPoint.isFixed = true; G.addHorizontal(a); G.addVertical(b); G.addHorizontal(c); G.addVertical(d)
  const A = F.DimensionOrientations.AlignedDimensionOrientation, D = s.sketchDimensions, wide = D.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, A, point(x0 + 1, y0 - 1, 0)); D.addDistanceDimension(d.startSketchPoint, d.endSketchPoint, A, point(x0 - 1, y0 + 1, 0))
  return [s, wide]
}
// Where the blocks are: apart, side by side, or with one corner in common.
const place = pick(["one", "apart", "beside", "corner", "three"]), spots = { one: [[0, 0]], apart: [[0, 0], [12, 1]], beside: [[0, 0], [5, 0]], corner: [[0, 0], [5, 3]], three: [[0, 0], [5, 0], [10, 3]] }[place]
const blocks = spots.map(([x, y], i) => { const [s, wide] = drawn(x, y, 5, 3), f = extrude(prof(s), "5 mm"); return { x, y, f, wide, i } })
const grooves = blocks.flatMap(({ x, y, f }) => [1, 3].filter(() => often(0.4)).map((off) => {
  const s = sketch(); if (often(0.7)) rect(s, x + off, y - 1, x + off + 0.4, y + 4); else rect(s, x - 0.5, y + off * 0.7, x + 6, y + off * 0.7 + 0.3)
  const e = root.features.extrudeFeatures, i = e.createInput(prof(s), CUT); i.setSymmetricExtent(value("40 mm"), true); i.participantBodies = [f.bodies.item(0)]; const g = e.add(i); g.isSuppressed = true; return g
}))
const top = (b) => b.f.bodies.item(0).faces.toArray().filter(isPlane).sort((p, q) => q.centroid.z - p.centroid.z)[0]
let on, first = blocks
if (often(0.5)) { on = sketch(top(blocks[0])); first = blocks.slice(1) } else { const p = root.constructionPlanes.createInput(); p.setByOffset(XY, value("30 mm")); on = sketch(root.constructionPlanes.add(p)) }
first.forEach((b) => (often(0.85) ? on.project(top(b)) : on.project(top(b).edges.item(0))))
const isEdge = (of) => of.objectType === "adsk::fusion::BRepEdge"
const own = on.sketchCurves.sketchLines.toArray(), spot = (x, y) => { const p = on.modelToSketchSpace(point(x, y, 0)); return point(p.x, p.y, 0) }
// One that is projected by itself has rules of its own.
const round = own.filter((l) => !isEdge(l.referencedEntity))
const kinds = [], hung = [], tried = (kind, work) => { try { work(); kinds.push(kind) } catch (e) { kinds.push(kind + ": " + e.message.slice(0, 90)) } }
if (often(0.6)) tried("spokes", () => {
  const b = pick(blocks), to = on.sketchPoints.add(spot(b.x + 0.7, b.y + 1.2)); to.isFixed = true
  own.filter((l) => { const [x, y] = at(l.startSketchPoint); return x >= b.x && x <= b.x + 5 && y >= b.y && y <= b.y + 3 }).forEach((l) => hung.push(line(on, l.startSketchPoint, to)))
})
if (often(0.4)) tried("offset", () => { const l = pick(round), [p, q] = [l.startSketchPoint.geometry, l.endSketchPoint.geometry], c = circle(on, (p.x + q.x) / 2 + 0.4, (p.y + q.y) / 2 + 0.6, 0.1); on.sketchDimensions.addOffsetDimension(l, c.centerSketchPoint, point(p.x, p.y, 0)); hung.push(c) })
if (often(0.4)) tried("angle", () => { const l = pick(round), p = l.startSketchPoint.geometry, q = line(on, point(p.x + 0.3, p.y + 0.4, 0), point(p.x + 1.1, p.y + 0.9, 0)); q.startSketchPoint.isFixed = true; on.sketchDimensions.addAngularDimension(l, q, point(p.x + 1, p.y + 0.6, 0)); hung.push(q) })
if (often(0.3)) tried("ring", () => circle(on, spot(2, 1).x, spot(2, 1).y, 7))
if (often(0.7)) tried("bodies", () => on.profiles.toArray().slice(0, 6).forEach((p) => { if (often(0.6)) hung.push(extrude(p, "2 mm")) }))
if (often(0.3)) tried("point", () => { const i = root.constructionPoints.createInput(); i.setByPoint(pick(own).startSketchPoint); hung.push(root.constructionPoints.add(i)) })
if (often(0.3)) tried("plane", () => { const i = root.constructionPlanes.createInput(); i.setByAngle(pick(own), value("90 deg"), XY); hung.push(root.constructionPlanes.add(i)) })
if (often(0.25)) tried("lost", () => pick(own).deleteMe())
const said = (f) => { try { return f() } catch (e) { return e.message.slice(0, 60) } }
const told = (h) => said(() => {
  const is = (kind) => h.objectType === "adsk::fusion::" + kind
  if (is("SketchCircle")) return at(h.centerSketchPoint)
  if (is("SketchLine")) return h.isValid ? [at(h.startSketchPoint), at(h.endSketchPoint)] : 0
  if (is("ExtrudeFeature")) return h.bodies.toArray().map((b) => { const c = b.physicalProperties.centerOfMass; return [b.volume, c.x, c.y, c.z].map(R) })
  const g = h.geometry; return (is("ConstructionPoint") ? [g] : [g.normal, g.origin]).flatMap((p) => [p.x, p.y, p.z].map(R))
})
// The ends of a line that follows an edge have to be on it.
const loose = () => own.filter((l) => l.isValid).filter((l) => {
  const of = l.referencedEntity, all = isEdge(of) ? [of] : of.edges.toArray(), p = [l.startSketchPoint, l.endSketchPoint].map(at)
  return !all.some((e) => { const q = ends(e).map((v) => [v.x, v.y]), same = (i, j) => Math.hypot(p[i][0] - q[j][0], p[i][1] - q[j][1]) < 1e-4; return (same(0, 0) && same(1, 1)) || (same(0, 1) && same(1, 0)) })
}).map((l) => told(l).join(" > "))
// Nothing where the sketch is left out. A body can be left out after some of the ways here and not after others.
const look = () => { const out = ma.issues().map((i) => i.name); return out.includes(on.name) ? null : { own: own.map(told), hung: hung.map((h) => ("timelineObject" in h && out.includes(h.name) ? null : told(h))), count: on.profiles.count, loose: loose() } }
const differ = (p, q) => p !== null && q !== null && (["own", "count"].some((k) => JSON.stringify(p[k]) !== JSON.stringify(q[k])) || p.hung.some((h, i) => h !== null && q.hung[i] !== null && JSON.stringify(h) !== JSON.stringify(q.hung[i])))
const state = () => JSON.stringify([blocks.map((b) => [b.f.extentOne.distance.expression, b.wide.parameter.expression]), grooves.map((g) => g.isSuppressed)])
const moves = [...blocks.flatMap((b) => [() => { const d = b.f.extentOne.distance; d.expression = d.expression.startsWith("-") ? "5 mm" : "-5 mm" }, () => { const w = b.wide.parameter; w.expression = w.expression === "50 mm" ? "56 mm" : "50 mm" }]), ...grooves.map((g) => () => { g.isSuppressed = !g.isSuppressed })]
blocks.forEach((b) => { b.f.extentOne.distance.expression = "5 mm"; b.wide.parameter.expression = "50 mm" })
const first_look = look(), begin = state(), seen = new Map([[begin, first_look]]), wrong = [], log = []
const step = (k) => {
  moves[k](); log.push(k); const s = state(), now = look(), was = seen.get(s)
  if (wrong.length === 0 && ((was !== undefined && differ(was, now)) || (now !== null && now.loose.length > 0))) wrong.push({ after: log.join(), state: s, was, now })
  if ((was ?? null) === null) seen.set(s, now)
}
for (let n = 0; n < 9; n++) step(Math.floor(rnd() * moves.length))
// And all back.
const odd = moves.map((_, k) => k).filter((k) => log.filter((l) => l === k).length % 2 === 1); while (odd.length > 0) step(odd.splice(Math.floor(rnd() * odd.length), 1)[0])
return { place, kinds, on: first.length < blocks.length, back: state() === begin && JSON.stringify(look()) === JSON.stringify(first_look), wrong }
