// A chamfer at the end of a shaft keeps its size and moves along. So does a fillet.
for (const [x, make] of [[0, chamfer], [3, fillet]]) {
  const shaft = rod(x, 0, 0.5, "30 mm").bodies.item(0)
  make(flat(shaft, "z", true).edges.toArray(), "1 mm")
  thread(barrel(shaft, 0.5), screw("M10x1.5", "6g", false))
}
return measure()