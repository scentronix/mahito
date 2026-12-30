const s = sketch(); circle(s, 0, 0, 1)
extrude(prof(s), "-7 mm")
return measure()
