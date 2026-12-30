box(0, 0, 3, 2, "10 mm")
rod(3, 1, 0.5, "10 mm")
const input = root.features.combineFeatures.createInput(body(0), collection([body(1)]))
input.operation = CUT
root.features.combineFeatures.add(input)
return measure()
