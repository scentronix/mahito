// Which members and parameters an extrusion from a round face has, and what the profile of a wall along open curves is.
const all = root.features.extrudeFeatures, X = F.ExtentDirections, UP = X.PositiveExtentDirection, IN = F.ThinExtrudeWallLocation.Side1
const get = (f) => { try { const v = f(); return v === undefined ? "undefined" : v } catch (e) { return `! ${e.message.slice(0, 120)}` } }
const kind = (o) => (o === null || typeof o !== "object" ? o : o.objectType.split("::").pop())
const dist = (x) => F.DistanceExtentDefinition.create(value(x)), plane = (z) => { const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value(z)); return root.constructionPlanes.add(i) }
const make = (p, set) => { const i = all.createInput(p, NEW); set(i); return all.add(i) }
const round = (x, z) => { const s = sketch(XZ), p = s.modelToSketchSpace(point(x, 0, z)); circle(s, p.x, p.y, 2); return make(prof(s), (i) => i.setSymmetricExtent(value("40 mm"), true)).sideFaces.item(0) }
const to = (e) => F.ToEntityExtentDefinition.create(e, false, null), square = (x) => { const s = sketch(); rect(s, x, 0, x + 1, 1); return prof(s) }
const told = (f) => {
  const q = (g) => { const v = get(g); return v !== null && typeof v === "object" ? `${v.name} = ${v.expression} (${v.role})` : v }
  const o = { start: get(() => kind(f.startExtent)), startOffset: q(() => f.startExtent.offset), taperOne: q(() => f.taperAngleOne), taperTwo: q(() => f.taperAngleTwo), symmetric: get(() => kind(f.symmetricExtent)), symTaper: q(() => f.symmetricExtent.taperAngle) }
  for (const n of ["One", "Two"]) o[n] = [get(() => kind(f[`extent${n}`])), q(() => f[`extent${n}`].distance), q(() => f[`extent${n}`].offset)]
  return { ...o, own: root.modelParameters.toArray().filter((p) => get(() => p.createdBy.name) === f.name).map((p) => `${p.name} ${p.role} ${p.expression}`), next: plane("99 mm").definition.offset.name }
}
const out = { round: {}, open: {} }; let x = 0
const ways = {
  distance: (i) => i.setOneSideExtent(dist("20 mm"), UP), angle: (i) => i.setOneSideExtent(dist("20 mm"), UP, value("0 deg")), simple: (i) => i.setDistanceExtent(false, value("20 mm")),
  symmetric: (i) => i.setSymmetricExtent(value("20 mm"), true), sides: (i) => i.setTwoSidesExtent(dist("20 mm"), dist("5 mm")),
  plane: (i) => i.setOneSideExtent(to(plane("20 mm")), UP), face: (i) => i.setOneSideExtent(to(round(x + 0.4, 5)), UP),
}
for (const [name, set] of Object.entries(ways)) { x += 5; out.round[name] = get(() => { const low = round(x + 0.4, -3); return told(make(square(x), (i) => { i.startExtent = F.FromEntityStartDefinition.create(low, value("0 mm")); set(i) })) }) }
const path = (f, s) => {
  const p = f.profile, lines = s.sketchCurves.toArray()
  const one = (e) => [kind(e), kind(get(() => e.entity)), lines.findIndex((l) => get(() => e.entity.equals(l)) === true), get(() => e.isOpposedToEntity)]
  return [kind(p), get(() => p.count), get(() => p.isClosed), get(() => Array.from({ length: p.count }, (_, i) => one(p.item(i)))), get(() => p.item(0).entity.parentSketch.name)]
}
const way = (picked, back = false, chain = false) => {
  const s = sketch(), at = [[0, 0], [2, 0], [2, 2], [4, 2]].map(([a, b]) => point(a, 20 + b + x, 0)), got = []; x += 5
  for (let i = 0; i < 3; i++) got.push(back ? line(s, at[i + 1], at[i]) : line(s, at[i], at[i + 1]))
  for (let i = 0; i < 2; i++) s.geometricConstraints.addCoincident(back ? got[i].startSketchPoint : got[i].endSketchPoint, back ? got[i + 1].endSketchPoint : got[i + 1].startSketchPoint)
  const open = root.createOpenProfile(picked.length === 1 ? got[picked[0]] : collection(picked.map((i) => got[i])), chain)
  const f = make(open, (i) => { i.setDistanceExtent(false, value("10 mm")); i.setThinExtrude(IN, value("1 mm")) }), now = path(f, s)
  f.timelineObject.rollTo(true); const before = get(() => path(f, s)); design.timeline.moveToEnd()
  return { open: [kind(open), get(() => open.profileLoops.count)], now, before }
}
for (const [name, args] of Object.entries({ in_order: [[0, 1, 2]], reversed: [[2, 1, 0]], from_middle: [[1, 2, 0]], middle_back: [[1, 0, 2]], drawn_back: [[0, 1, 2], true], chained: [[0], false, true], chained_middle: [[1], false, true], chained_back: [[1], true, true], one: [[1]] })) out.open[name] = get(() => way(...args))
return out
