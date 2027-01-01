// Bars that hardly turn: what their long edges are.
for (const [i, angle] of [0.1, 0.5, 1, 2].entries()) twist(rectAt(0, 0.5, 0.5, 3 * i), spindle(3 * i, 0, 2), angle)
return measure()
