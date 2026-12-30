// Two blends that take a face between them, to the last bit.
const flat2 = (x, d, h) => { const s = sketch(); rect(s, x, 0, x + 4, d); return extrude(prof(s), h).bodies.item(0) }
const level = (b, z) => b.edges.toArray().filter((e) => isLine(e) && Math.abs(e.pointOnEdge.z - z) < 1e-6 && Math.abs(e.startVertex.geometry.x - e.endVertex.geometry.x) > 1e-6)
fillet(level(flat2(0, 2, "10 mm"), 1), "10 mm")
chamfer(level(flat2(10, 2, "10 mm"), 1), "10 mm")
const s = sketch(); circle(s, 22, 0, 1); const pin = extrude(prof(s), "10 mm").bodies.item(0)
fillet(pin.edges.toArray(), "5 mm")
return measure()
