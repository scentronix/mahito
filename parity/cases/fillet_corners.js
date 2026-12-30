box(0, 0, 4, 2.5, "6 mm")
fillet(body().edges.toArray().filter(along("z")), "3 mm")
return measure()
