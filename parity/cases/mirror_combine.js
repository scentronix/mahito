// A mirror that makes each body one with its image: that only touch, that overlap, across a face of its own, and two at once.
const { mirrorFeatures: mirrors } = root.features
const mirror = (plane, ...bodies) => { const input = mirrors.createInput(collection(bodies), plane); input.isCombine = true; return mirrors.add(input) }
const block = (x0, y0, x1, y1) => box(x0, y0, x1, y1, "10 mm").bodies.item(0)
mirror(root.yZConstructionPlane, block(0, 0, 2, 1))
const over = mirror(root.yZConstructionPlane, block(-0.5, 2, 2, 3))
const own = block(1, 4, 2, 5); mirror(flat(own, "x", true), own)
mirror(root.yZConstructionPlane, block(0, 6, 2, 7), block(0, 8, 2, 9))
// Copies are as large as what they are copies of, but for the last digits, so those don't count for the order.
const key = (b) => [-b.volume, ...b.centre].map((v) => Math.round(v * 1e6))
const all = () => measure().map((b) => [key(b), b]).sort(([p], [q]) => p.map((v, i) => v - q[i]).find((d) => d !== 0) ?? 0).map(([, b]) => b)
return [all(), over.isCombine]
