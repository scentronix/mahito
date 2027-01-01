// Bodies taken apart into their faces, without one of them, and turned round.
const fs = root.features, block = (x, y) => box(x, y, x + 3, y + 2, "10 mm").bodies.item(0)
const three = (x, y) => SF.extrude(SF.open(SF.lines(sketch(), [[x, y + 2], [x, y], [x + 3, y], [x + 3, y + 2]])[0]), "20 mm").bodies.item(0)
fs.unstitchFeatures.add(collection(SF.sides(block(0, 0), [1.5, 1, 1])), false)
fs.unstitchFeatures.add(collection(SF.sides(block(5, 0), [6.5, 1, 1], [8, 1, 0.5])), false)
fs.unstitchFeatures.add(collection(SF.sides(block(10, 0), [11.5, 1, 1])), true)
fs.unstitchFeatures.add(collection(SF.sides(three(0, 5), [1.5, 5, 1])), false); fs.unstitchFeatures.add(collection([three(8, 5)]))
{ const s = sketch(); circle(s, 20, 1, 1); fs.unstitchFeatures.add(collection([extrude(prof(s), "20 mm").bodies.item(0)])) }
// Without a face: of a box, of a rod, and the middle one of three.
fs.surfaceDeleteFaceFeatures.add(SF.sides(block(0, 10), [1.5, 11, 1])[0]); fs.surfaceDeleteFaceFeatures.add(SF.sides(block(5, 10), [5, 11, 0.5])[0])
{ const s = sketch(); circle(s, 12, 11, 1); fs.surfaceDeleteFaceFeatures.add(SF.sides(extrude(prof(s), "20 mm").bodies.item(0), [12, 11, 2])[0]) }
fs.surfaceDeleteFaceFeatures.add(SF.sides(three(16, 10), [17.5, 10, 1])[0])
// Turned round: a sheet, two sides, a tube, a box without its lid.
const turn = (b) => fs.reverseNormalFeatures.add(collection([b]))
turn(SF.sheet([[0, 15], [3, 15], [3, 17], [0, 17]])); turn(three(5, 15)); turn(SF.extrude(SF.open(circle(sketch(), 14, 16, 1)), "20 mm").bodies.item(0))
{ const b = block(18, 15); fs.surfaceDeleteFaceFeatures.add(SF.sides(b, [19.5, 16, 1])[0]); turn(root.bRepBodies.item(root.bRepBodies.count - 1)) }
return SF.all()
