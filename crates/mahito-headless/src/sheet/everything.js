// Something of everything there is to sheet metal, for the test that every member has code.
const F = adsk.fusion, C = adsk.core, given = C.ObjectCollection.create()
const line = (s, ...at) => at.slice(1).map((p, i) => s.sketchCurves.sketchLines.addByTwoPoints(point(...at[i], 0), point(...p, 0)))
const part = root.occurrences.addNewSheetMetalComponent(C.Matrix3D.create())
part.activate()
const own = part.component, flanges = own.features.flangeFeatures, plan = own.sketches.add(own.xYConstructionPlane)
plan.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(6, 4, 0))
const flat = flanges.createBaseFlangeInput([plan.profiles.item(0)])
const plate = flanges.add(flat), sheet = plate.bodies.item(0)
// Its own rule before that of the library, which cannot be changed.
own.activeSheetMetalRule.thickness.expression = "2.5 mm"
const rules = design.designSheetMetalRules, thin = rules.addByCopy(design.librarySheetMetalRules.itemByName("Steel (mm)"), "thin")
thin.thickness.expression = "2 mm"
own.activeSheetMetalRule = thin
const top = () => own.bRepBodies.item(0).edges.toArray().find((e) => Math.abs(e.pointOnEdge.z - 0.2) < 1e-6 && Math.abs(e.pointOnEdge.x - 6) < 1e-6)
const bent = flanges.createEdgeFlangeInput([top()], value("15 mm")), widths = bent.edgeDefinitions, edge = widths.item(0).edge
const all = [widths.item(0), widths.addSymmetricEdge(edge, value("10 mm")), bent.bendRadiusOverride]
const flange = (set) => {
  const input = flanges.createEdgeFlangeInput([top()], value("15 mm")), on = input.edgeDefinitions.item(0).edge
  input.edgeDefinitions.item(0).deleteMe()
  set(input.edgeDefinitions, on)
  return flanges.add(input)
}
const wall = flange((list, on) => list.addTwoSidedEdge(on, value("10 mm"), value("8 mm")))
const sides = [wall.definition.edgeDefinitions.item(0), wall.bendRadiusOverride]
wall.isSuppressed = true
const other = flange((list, on) => list.addTwoOffsetsEdge(on, value("-10 mm"), value("-12 mm"))).definition
const third = flanges.createEdgeFlangeInput([own.bRepBodies.item(0).edges.toArray().find((e) => Math.abs(e.pointOnEdge.z - 0.2) < 1e-6 && Math.abs(e.pointOnEdge.y - 4) < 1e-6)], value("15 mm"))
all.push(...sides, other.edgeDefinitions.item(0), third.edgeDefinitions.item(0))
// A strip of its own for the contour flanges, and an edge of it for every hem.
const track = own.sketches.add(own.xZConstructionPlane), first = line(track, [20, 0], [24, 0], [24, 3])
const open = own.createOpenProfile(first[0], true), strip = flanges.createContourFlangeInput([open], value("20 mm"))
strip.setTwoSidesDirection(value("10 mm"), value("10 mm"))
const channel = flanges.add(strip), hems = own.features.hemFeatures
const free = () => channel.bodies.item(0).edges.toArray().find((e) => Math.abs(e.pointOnEdge.x - 20) < 1e-6 && Math.abs(e.length - 2) < 1e-6)
const [size, gap, position] = [value("8 mm"), value("2 mm"), F.BendPositionTypes.StartEdgeBendPositionType]
const HEMS = { Flat: [size], Open: [size, gap], Rolled: [gap, value("200 deg")], Teardrop: [gap, value("14 mm"), value("1 mm")], Rope: [value("20 mm"), gap, gap], Double: [gap, value("16 mm"), gap] }
all.push(open, strip, strip.bendRadiusOverride, channel.definition)
for (const [kind, given] of Object.entries(HEMS)) {
  const input = hems.createHemFeatureInput()
  input[`set${kind}Hem`](free(), ...given, false, position)
  const hem = hems.add(input)
  all.push(input, hem, hem.definition)
  hem.isSuppressed = true
}
// The first sheet, whose bend is unfolded and refolded.
const folds = own.features.unfoldFeatures, back = own.features.refoldFeatures, [, inner] = own.bRepBodies.item(0).getBendFaces()
const opened = folds.createInput(own.bRepBodies.item(0).faces.toArray().filter((f) => f.geometry.surfaceType === 0).sort((a, b) => b.area - a.area)[0])
opened.bendFaces = inner
const unfold = folds.add(opened), closing = back.createInput(unfold)
all.push(folds, back, opened, unfold, closing, back.add(closing))
return [all, hems, plate.definition.profiles.length, thin.isUsed, sheet.isSheetMetal]
