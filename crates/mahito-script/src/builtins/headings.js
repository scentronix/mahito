// What `push` and `pull` share: how to read what may not be there, and which way a row of a pattern goes in
// Fusion. Along an edge it goes as the first of its coedges runs.
(() => {
  const read = (target, name) => { try { return target[name] ?? undefined; } catch { return undefined; } };
  const list = (c) => (c === undefined || c === null ? [] : Array.isArray(c) ? c : c.toArray());
  const xyz = (p) => [p.x, p.y, p.z];
  // None for what is not a straight edge.
  const heading = (edge) => {
    if (read(read(edge, "geometry"), "curveType") !== adsk.core.Curve3DTypes.Line3DCurveType) return undefined;
    const run = read(read(edge, "coEdges")?.item(0), "isOpposedToEdge");
    if (run === undefined) return undefined;
    const [from, to] = [edge.startVertex, edge.endVertex].map((v) => xyz(v.geometry));
    return from.map((v, i) => (run ? v - to[i] : to[i] - v));
  };
  return { read, list, xyz, heading };
})()
