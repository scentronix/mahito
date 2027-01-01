// What `push` and `pull` both need to say which way a row of a pattern goes in Fusion: along an edge as the first
// of its coedges runs, and what a body is known by. And, with `inspect`, at which end of a round face a thread begins.
(() => {
  const read = (target, name) => { try { return target[name] ?? undefined; } catch { return undefined; } };
  const xyz = (p) => [p.x, p.y, p.z];
  // None for what is not a straight edge.
  const heading = (edge) => {
    if (read(read(edge, "geometry"), "curveType") !== adsk.core.Curve3DTypes.Line3DCurveType) return undefined;
    const run = read(read(edge, "coEdges")?.item(0), "isOpposedToEdge");
    if (run === undefined) return undefined;
    const [from, to] = [edge.startVertex, edge.endVertex].map((v) => xyz(v.geometry));
    return from.map((v, i) => (run ? v - to[i] : to[i] - v));
  };
  // The way to the high end of a round face. Its first parameter runs there, which is against the axis of a face that was
  // mirrored.
  const highEnd = (face) => {
    const way = xyz(face.geometry.axis), from = xyz(face.pointOnFace);
    const along = (by) => face.evaluator.getParameterAtPoint(adsk.core.Point3D.create(...from.map((v, i) => v + by * way[i])))[1].x;
    return along(0.001) < along(0) ? way.map((v) => -v) : way;
  };
  // The middle of the faces of a body, and their area.
  const spread = (b) => {
    const faces = b.faces.toArray(), area = faces.reduce((sum, f) => sum + f.area, 0), middle = [0, 0, 0];
    for (const f of faces) xyz(f.centroid).forEach((v, i) => { middle[i] += v * f.area / area; });
    return { middle, area };
  };
  const facing = (face) => ({ on: xyz(face.pointOnFace), looks: xyz(face.evaluator.getNormalAtPoint(face.pointOnFace)[1]) });
  // What a body is known by. Fusion has the centre of a surface body at the origin, and that of a splinter too, so those
  // are known by their faces, and by a point on one and the way it looks there. `place` in `exchange.rs` does the same.
  const knownBy = (b) => {
    // At the accuracy Fusion takes by itself, a body can be off by several per cent.
    const props = b.getPhysicalProperties(adsk.fusion.CalculationAccuracy.VeryHighCalculationAccuracy);
    const centre = xyz(props.centerOfMass), { volume } = props;
    return volume < 1e-6 && centre.every((v) => v === 0) ? { ...spread(b), ...facing(b.faces.item(0)) } : { centre, volume };
  };
  return { read, xyz, heading, highEnd, spread, knownBy };
})()
