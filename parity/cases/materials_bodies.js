// What a body is made of when it is cut, copied, joined or combined, and what it weighs.
const own = (name, density) => { const m = design.materials.addByCopy(design.materials.item(0), name); m.materialProperties.itemById("structural_Density").value = density; return m }
const light = own("Case light", 100), middle = own("Case middle", 1000), heavy = own("Case heavy", 9000)
root.material = middle
const cube = (x, y = 0) => box(x, y, x + 1, y + 1, "1 cm").bodies.item(0)
const cutBody = cube(0), source = cube(3), older = cube(6), younger = cube(8)
for (const b of [cutBody, source, older]) b.material = light
younger.material = heavy
{ const s = sketch(); rect(s, 0.4, -1, 0.6, 2); extrude(prof(s), "1 cm", CUT) }
{ const f = root.features.mirrorFeatures; f.add(f.createInput(collection([source]), XZ)) }
source.material = heavy
{ const s = sketch(); rect(s, 6.5, 0.2, 8.5, 0.8); extrude(prof(s), "1 cm", JOIN) }
const target = cube(12), tool = box(12.5, 0, 14, 1, "1 cm").bodies.item(0)
target.material = heavy
{ const f = root.features.combineFeatures, i = f.createInput(target, collection([tool])); i.operation = JOIN; f.add(i) }
const weigh = (it) => { const p = it.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy), c = p.centerOfMass; return { mass: p.mass * 1000, density: p.density * 1e6, centre: [c.x, c.y, c.z] } }
const bodies = root.bRepBodies.toArray().map((b) => ({ material: b.material.name, volume: b.volume, ...weigh(b) }))
return [...bodies.sort((a, b) => a.centre[0] - b.centre[0] || a.centre[1] - b.centre[1]), { first: root.material.name, ...weigh(root) }]
