// Surfaces next to solids: what a component weighs then, what the features say, and what a change of them does.
const size = (c) => { const p = c.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy), m = p.centerOfMass; return [p.volume, p.area, p.density > 0, m.x, m.y, m.z] }
const s = sketch(), bend = SF.lines(s, [[5, 0], [9, 0], [9, 3]])
const sheet = SF.extrude(SF.open(bend[0]), "20 mm"), alone = size(root)
box(0, 0, 1, 1, "10 mm")
const pipe = (() => { const t = sketch(); circle(t, 20, 0, 1); return SF.extrude(prof(t), "20 mm") })()
const told = (f) => { const p = f.profile; return [f.isSolid, f.operation === NEW, f.startFaces.count, f.endFaces.count, f.sideFaces.count, f.faces.count, ...(p.objectType === "adsk::fusion::Path" ? [p.count, p.isClosed] : ["profile"])] }
const out = [alone, size(root), told(sheet), told(pipe), SF.all()]
sheet.extentOne.distance.expression = "-30 mm"; out.push(SF.all())
return out
