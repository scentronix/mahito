// Slots of the two other shapes beside a flange. Of what is too little to stay, a round one leaves its corner.
const part = (x, how, ...by) => {
  SM.base([x, 0, x + 4, 5])
  const input = SM.flanges().createEdgeFlangeInput([SM.at(x + 4, 2.5, 0.25)], value("15 mm")), list = input.edgeDefinitions, { edge } = list.item(0)
  list.item(0).deleteMe()
  list[how](edge, ...by.map(value))
  SM.flanges().add(input)
}
part(0, "addTwoOffsetsEdge", "-6 mm", "-10 mm")
SM.rule().reliefShape = F.BendReliefShapes.RoundBendReliefShape
SM.rule().reliefDepth.expression = "Thickness"
return measure()
