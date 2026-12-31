// Edge flanges by every bend position and height datum, up and down, one with a radius of its own.
const P = F.BendPositionTypes, D = F.FlangeHeightDatumTypes
const one = (x, position, datum, angle, z, set = () => {}) => {
  SM.base([x, 0, x + 4, 3])
  SM.edge(SM.at(x + 4, 1.5, z), "20 mm", (f) => { f.bendPositionType = P[position + "BendPositionType"]; f.heightDatumType = D[datum + "FlangeHeightDatumType"]; f.angle = value(angle); set(f) })
}
one(0, "StartEdge", "OuterFaces", "90 deg", 0.25)
one(10, "Inside", "InnerFaces", "60 deg", 0)
one(20, "Outside", "OuterFaces", "120 deg", 0.25, (f) => { f.isFlipped = true })
one(30, "TangentToSide", "TangentToBend", "180 deg", 0.25)
one(40, "Inside", "OuterFaces", "-45 deg", 0.25, (f) => f.bendRadiusOverride.setOverride(value("4 mm")))
return measure()
