box(0, 0, 3, 2, "10 mm")
chamfer(body().edges.toArray().filter(e => along("z")(e) && e.pointOnEdge.x < 1 && e.pointOnEdge.y > 1), "2 mm")
return measure()
