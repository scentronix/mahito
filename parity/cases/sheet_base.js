// Base flanges to each side of their sketch, by a rule whose thickness changed afterwards.
SM.base([0, 0, 6, 4])
SM.base([10, 0, 15, 4], "SideTwo")
SM.base([[20, 0], [26, 1], [24, 5]], "Centered")
SM.rule().thickness.expression = "2 mm"
return measure()
