// A copy keeps its material when a pattern grows, and a new one gets that of what it is a copy of.
// With all of these in one design Fusion gives some copies plain steel, which it does not when they are apart.
const own = (name, density) => { const m = design.materials.addByCopy(design.materials.item(0), name); m.materialProperties.itemById("structural_Density").value = density; return m }
const light = own("Case light", 100), middle = own("Case middle", 1000), heavy = own("Case heavy", 9000)
const rows = root.features.rectangularPatternFeatures, spacing = F.PatternDistanceType.SpacingPatternDistanceType
const row = (things, one) => {
  const input = rows.createInput(collection(things), root.xConstructionAxis, value(one), value("2 cm"), spacing)
  if ("quantityTwo" in input) input.quantityTwo = value("1") // Fusion would make three rows.
  return rows.add(input)
}
const block = (x, y) => box(x, y, x + 1, y + 1, "1 cm")
// On both sides.
{ const s = sketch(); circle(s, 30, 0, 0.5); const a = extrude(prof(s), "1 cm", NEW), p = a.bodies.item(0); p.material = light
  const f = root.features.circularPatternFeatures, input = f.createInput(collection([a]), root.zConstructionAxis)
  input.quantity = value("4"); input.totalAngle = value("120 deg"); input.isSymmetric = true
  const made = f.add(input); p.material = heavy; made.quantity.expression = "5" }
// Two sources, a count that shrinks and grows again.
{ const a = block(0, 0), b = block(0, 2), [p, q] = [a, b].map((f) => f.bodies.item(0)); p.material = light; q.material = middle
  const made = row([a, b], "3"); made.quantityOne.expression = "2"; p.material = heavy; made.quantityOne.expression = "4" }
const weigh = (b) => { const p = b.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy), c = p.centerOfMass; return { material: b.material.name, mass: p.mass * 1000, centre: [c.x, c.y, c.z] } }
return root.bRepBodies.toArray().map(weigh).sort((a, b) => Math.round((a.centre[1] - b.centre[1]) * 1e3) || a.centre[0] - b.centre[0] || a.mass - b.mass)
