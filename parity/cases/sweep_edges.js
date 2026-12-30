// Along the edges round the top of a plate with round corners.
box(-3, 0, 3, 4, "10 mm"); fillet(body().edges.toArray().filter(along("z")), "10 mm")
const rim = body().edges.toArray().find((e) => isLine(e) && e.pointOnEdge.z > 0.9 && Math.abs(e.pointOnEdge.y) < 1e-6)
sweep(prof(facing((s, at) => circle(s, ...at(0, 1), 0.2))), rim, CUT)
return measure()
