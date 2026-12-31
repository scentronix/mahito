// The square corner relief, on bends of 90 and 60 degrees, the second set back.
SM.base([0, 0, 6, 4])
const r = SM.rule()
r.twoBendReliefShape = F.TwoBendReliefShapes.SquareTwoBendReliefShape
r.twoBendReliefPlacement = F.TwoBendReliefPlacements.IntersectionTwoBendReliefPlacement
SM.edge([SM.at(6, 2, 0.25), SM.at(3, 4, 0.25)], "15 mm")
SM.base([10, 0, 16, 4])
SM.edge([SM.at(16, 2, 0.25), SM.at(13, 4, 0.25)], "20 mm", (f) => { f.angle = value("90 deg"); f.bendPositionType = F.BendPositionTypes.InsideBendPositionType })
return measure()
