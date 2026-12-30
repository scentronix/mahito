// Only the bodies that it meets are cut down.
box(0, 0, 3, 2, "10 mm"); box(6, 0, 8, 2, "10 mm")
rod(1, 1, 1.5, "8 mm", INTERSECT)
return measure()
