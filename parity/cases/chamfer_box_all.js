box(0, 0, 3, 2, "10 mm")
chamfer(body().edges.toArray(), "2 mm")
return measure()
