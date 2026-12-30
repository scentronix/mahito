rod(0, 0, 1, "10 mm")
chamfer(body().edges.toArray().filter(e => e.pointOnEdge.z > 0.9), "2 mm")
return measure()
