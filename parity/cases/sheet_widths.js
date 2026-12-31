// Flanges of part of their edge: which end is the first, what is too little to stay, and one past the end.
const part = (x, how, ...by) => {
  SM.base([x, 0, x + 4, 5])
  const input = SM.flanges().createEdgeFlangeInput([SM.at(x + 4, 2.5, 0.25)], value("15 mm")), list = input.edgeDefinitions, { edge } = list.item(0)
  list.item(0).deleteMe()
  list[how](edge, ...by.map(value))
  SM.flanges().add(input)
}
part(0, "addSymmetricEdge", "10 mm"); SM.trim()
part(10, "addTwoSidedEdge", "8 mm", "14 mm")
part(20, "addTwoOffsetsEdge", "-6 mm", "5 mm")
return measure()
