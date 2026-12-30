// Along an edge between a flat and a round face the fillet has more room at the ends of an arc than
// in the middle of it, or less.
rod(0, 0, 1, "10 mm")
box(0.8, -2, 2, 2, "10 mm", CUT)
fillet(body().edges.toArray().filter(along("z")), "1 mm", false)
return measure()
