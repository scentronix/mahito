// A component hands its material down to all that is in it, and the centre of an assembly counts the mass.
const own = (name, density) => { const m = design.materials.addByCopy(design.materials.item(0), name); m.materialProperties.itemById("structural_Density").value = density; return m }
const light = own("Case light", 100), middle = own("Case middle", 1000), heavy = own("Case heavy", 9000)
root.material = middle
const at = (x) => { const m = C.Matrix3D.create(); m.translation = vector(x, 0, 0); return m }
const cube = (c, x = 0) => { const s = c.sketches.add(c.xYConstructionPlane); rect(s, x, 0, x + 1, 1); return c.features.extrudeFeatures.addSimple(prof(s), value("1 cm"), NEW).bodies.item(0) }
const outer = root.occurrences.addNewComponent(at(10)), a = outer.component, inner = a.occurrences.addNewComponent(at(5)), b = inner.component
const empty = [a.material === null, b.material === null]
cube(b).material = heavy
const read = [a.material.name, root.material.name]
a.material = light
const later = [cube(b, 2), cube(a), cube(a.occurrences.addNewComponent(at(-5)).component)].map((it) => it.material.name)
b.bRepBodies.item(1).material = heavy
cube(root)
root.occurrences.addExistingComponent(b, at(-20))
const weigh = (it) => { const p = it.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy), c = p.centerOfMass; return { mass: p.mass * 1000, density: p.density * 1e6, centre: [c.x, c.y, c.z] } }
return [{ empty, read, later }, ...design.allComponents.toArray().map((c) => ({ material: c.material.name, bodies: c.bRepBodies.toArray().map((x) => x.material.name), ...weigh(c) })).sort((a, b) => a.mass - b.mass)]
