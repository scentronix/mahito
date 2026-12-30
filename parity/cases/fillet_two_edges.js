box(0, 0, 3, 2, "10 mm")
fillet(body().edges.toArray().filter(e => ends(e).every(p => p.z > 0.99) && (along("x")(e) && ends(e)[0].y < 0.1 || along("y")(e) && ends(e)[0].x < 0.1)), "2 mm")
return measure()
