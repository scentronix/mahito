// The straight edges of partial revolves, by what a pattern about each of them turns: a small block, by another angle for each revolve.
const block = box(20, 0, 21, 2, "5 mm").bodies.item(0), revolves = root.features.revolveFeatures, rings = root.features.circularPatternFeatures
for (const [y, angle, by] of [[0, "130 deg", "50 deg"], [5, "-130 deg", "40 deg"], [10, "200 deg", "30 deg"]]) {
  const s = sketch(); rect(s, 2, y, 3, y + 1)
  const turn = revolves.createInput(prof(s), root.yConstructionAxis, NEW); turn.setAngleExtent(false, value(angle))
  for (const e of revolves.add(turn).bodies.item(0).edges.toArray().filter((e) => e.geometry.objectType.endsWith("Line3D"))) {
    const i = rings.createInput(collection([block]), e); i.quantity = value("2"); i.totalAngle = value(by); rings.add(i)
  }
}
return measure()
