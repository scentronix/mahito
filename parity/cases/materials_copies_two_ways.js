// As materials_copies, for a pattern in two directions and for the pieces of a body.
const own = (name, density) => { const m = design.materials.addByCopy(design.materials.item(0), name); m.materialProperties.itemById("structural_Density").value = density; return m }
const light = own("Case light", 100), middle = own("Case middle", 1000), heavy = own("Case heavy", 9000)
const rows = root.features.rectangularPatternFeatures, spacing = F.PatternDistanceType.SpacingPatternDistanceType
// Two directions.
{ const p = box(0, 10, 1, 11, "1 cm").bodies.item(0); p.material = light
  const input = rows.createInput(collection([p]), root.xConstructionAxis, value("2"), value("2 cm"), spacing)
  input.setDirectionTwo(root.yConstructionAxis, value("2"), value("2 cm"))
  const made = rows.add(input); p.material = heavy; made.quantityOne.expression = "3" }
// The pieces of a copied body.
{ const a = box(0, 20, 4, 21, "1 cm"); a.bodies.item(0).material = light
  const s = sketch(); rect(s, 1.5, 19.5, 2, 21.5); const cut = extrude(prof(s), "1 cm", CUT)
  root.bRepBodies.toArray().find((b) => { const c = b.physicalProperties.centerOfMass; return c.y > 20 && c.y < 21 && c.x < 1 }).material = heavy
  const input = rows.createInput(collection([a, cut]), root.yConstructionAxis, value("2"), value("2 cm"), spacing)
  if ("quantityTwo" in input) input.quantityTwo = value("1") // Fusion would make three rows.
  rows.add(input) }
const weigh = (b) => { const p = b.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy), c = p.centerOfMass; return { material: b.material.name, mass: p.mass * 1000, centre: [c.x, c.y, c.z] } }
return root.bRepBodies.toArray().map(weigh).sort((a, b) => Math.round((a.centre[1] - b.centre[1]) * 1e3) || a.centre[0] - b.centre[0] || a.mass - b.mass)
