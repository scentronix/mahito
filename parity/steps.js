// Measures a design, in Fusion for `golden` and in Mahito for the test: where each of its parts is, and then,
// rolled back to each of its features, [volume, area, faces, x, y, z] of the bodies in the part it belongs to.
const best = adsk.fusion.CalculationAccuracy.VeryHighCalculationAccuracy
const round = (x) => Math.round(x * 1e9) / 1e9 || 0 // the last digits are not always the same in Fusion
const places = root.occurrences.toArray().map((o) => ({ name: o.name, measured: [o.transform2.asArray().map(round)] }))
const items = design.timeline.toArray().map(({ entity, name }, i) => ({ entity, name, after: i + 1 }))
const steps = items.filter(({ entity }) => /Feature$/.test(entity.objectType)).map(({ entity, name, after }) => ({ part: entity.parentComponent, name, after }))
return places.concat(steps.map(({ part, name, after }) => {
  design.timeline.markerPosition = after
  const measured = part.bRepBodies.toArray().map((body) => {
    const { volume, area, centerOfMass: { x, y, z } } = body.getPhysicalProperties(best)
    return [volume, area, body.faces.count, x, y, z].map(round)
  })
  return { name: `${part.name}/${name}`, measured: measured.sort((a, b) => b[0] - a[0]) }
}))
