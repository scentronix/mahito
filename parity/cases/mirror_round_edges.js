// The round edges of a mirrored pin run as in the mirror.
const mirrors = root.features.mirrorFeatures
for (const [k, plane] of [YZ, XZ].entries()) mirrors.add(mirrors.createInput(collection([rod(3 + 3 * k, 3, 0.5, "5 mm")]), plane))
return measure().sort((a, b) => a.centre[0] - b.centre[0])
