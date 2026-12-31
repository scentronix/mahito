// By a rule that trims two bends: four mitred walls, two on corners that are not square, two inside a corner, two
// without mitres, and two features beside each other of which the later is set back.
SM.base([0, 0, 6, 4]); SM.trim()
SM.edge([SM.at(6, 2, 0.25), SM.at(3, 4, 0.25), SM.at(0, 2, 0.25), SM.at(3, 0, 0.25)], "15 mm")
SM.base([[10, 0], [16, 0], [18, 3], [10, 4]])
SM.edge([SM.at(13, 0, 0.25), SM.at(17, 1.5, 0.25)], "15 mm", (f) => { f.angle = value("60 deg") })
SM.base([[20, 0], [28, 0], [28, 4], [24, 4], [24, 8], [20, 8]])
SM.edge([SM.at(26, 4, 0.25), SM.at(24, 6, 0.25)], "15 mm", (f) => { f.angle = value("60 deg") })
SM.base([30, 0, 36, 4])
SM.edge([SM.at(36, 2, 0.25), SM.at(33, 4, 0.25)], "15 mm", (f) => { f.isMiteredCorners = false })
SM.base([40, 0, 46, 4])
SM.edge(SM.at(43, 4, 0.25), "15 mm")
SM.edge(SM.at(46, 2, 0.25), "15 mm", (f) => { f.bendPositionType = F.BendPositionTypes.TangentToSideBendPositionType })
return measure()
