// A groove lists the plate, not the block beside it. A slot before it gets deeper and cuts the plate in two:
// the groove keeps to both pieces.
box(12, 0, 13, 1, "10 mm"); box(0, 0, 10, 2, "10 mm")
const slot = box(4, -1, 4.5, 3, "5 mm", CUT)
box(0, 1.6, 10, 1.8, "3 mm", CUT)
slot.extentOne.distance.expression = "10 mm"
return measure()
