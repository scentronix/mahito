// Reads another program's design, feature by feature, into the outline of a Mahito document: the
// way back from `push`. It has to roll the timeline to each feature to see what that was made
// from, so whoever runs it throws the changes away afterwards.
//
// What Mahito's own modeller has no answer to is told in `beyond`, a feature at a time. `sheet_pull.js` reads sheet metal.
(params, S, { read, list, xyz, heading, highEnd }, sheets) => {
  const C = adsk.core, F = adsk.fusion, notes = [], beyond = [], jointsWithLimits = [];
  const kind = (o) => (o === undefined || o === null ? "nothing" : o.objectType.split("::").pop());
  const far = (a, b) => Math.hypot(...a.map((v, i) => v - b[i]));
  const native = (o) => read(o, "nativeObject") ?? o;
  const words = (name) => name.replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase().replace(/ definition$/, "");
  const cannot = (what) => { throw new Error(`beyond:${what}`); };
  const quantity = (p) => ({ name: p.name, expression: p.expression, value: p.value });

  if (!design) __mh.fail("NO_DESIGN", "The document has no design to pull.");
  if (design.designType !== F.DesignTypes.ParametricDesignType) throw new Error("This design keeps no history, so there is no timeline to read.");
  const timeline = design.timeline, end = timeline.markerPosition;

  const components = [{ id: "root", name: root.name }], ids = new Map([[root.id, "root"]]);
  const idOf = (entity) => `f${entity.timelineObject.index + 1}`;
  // Where the parts in the root are, before the timeline is rolled back. Others cannot be pinned.
  const stood = new Map();

  // --- telling things by where they are ---------------------------------------------------------

  // Only a copy can lie in another body. Which of them one is their order tells.
  const nth = (own, { centre, volume }) => {
    if (!items.some((entity) => kind(entity) === "CopyPasteBody")) return 0;
    const all = list(own.parentComponent.bRepBodies), older = all.slice(0, all.findIndex((b) => b.equals(own)));
    return older.filter((b) => {
      const props = b.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy);
      return Math.abs(props.volume - volume) < 1e-6 * volume && far(xyz(props.centerOfMass), centre) < 1e-6;
    }).length;
  };
  const body = (b) => {
    // At the accuracy Fusion takes by itself, a body can be off by several per cent.
    const own = native(b), props = own.isSolid ? own.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy) : own.physicalProperties;
    const it = { centre: xyz(props.centerOfMass), volume: props.volume }, n = own.isSolid ? nth(own, it) : 0;
    return { component: ids.get(own.parentComponent.id), ...it, ...(n > 0 ? { nth: n } : {}) };
  };
  const face = (f) => { const own = native(f); return { face: "", at: xyz(own.pointOnFace), body: body(own.body) }; };
  const edge = (e) => { const own = native(e); return { between: ["", ""], at: xyz(own.pointOnEdge), body: body(own.body) }; };
  const profile = (p) => {
    if (kind(p) !== "Profile") cannot(`a profile that is a ${words(kind(p))}`);
    const { area, centroid } = p.areaProperties(F.CalculationAccuracy.HighCalculationAccuracy), from = native(p.parentSketch);
    return { sketch: idOf(from), centre: xyz(from.sketchToModelSpace(centroid)), area };
  };
  const profiles = (feature) => { const p = feature.profile; return (kind(p) === "ObjectCollection" || Array.isArray(p) ? list(p) : [p]).map(profile); };
  const origin = (component, options) => (entity) => {
    const own = native(entity);
    return Object.keys(options).find((name) => component[options[name]].equals(own));
  };
  const planeOf = (component, entity) => {
    if (kind(entity) === "BRepFace") return { face: face(entity) };
    if (kind(entity) !== "ConstructionPlane") cannot(`a plane that is a ${words(kind(entity))}`);
    const name = origin(component, { XY: "xYConstructionPlane", XZ: "xZConstructionPlane", YZ: "yZConstructionPlane" })(entity);
    return name ? { origin: name } : { feature: idOf(entity) };
  };
  const axisOf = (component, entity) => {
    const what = kind(entity);
    if (what === "BRepEdge") return { edge: edge(entity) };
    if (what === "BRepFace") return { face: face(entity) };
    if (what === "SketchLine") return { line: [idOf(entity.parentSketch), drawn.get(idOf(entity.parentSketch)).curve(entity)] };
    if (what !== "ConstructionAxis") cannot(`an axis that is a ${words(what)}`);
    const name = origin(component, { X: "xConstructionAxis", Y: "yConstructionAxis", Z: "zConstructionAxis" })(entity);
    return name ? { origin: name } : { feature: idOf(entity) };
  };
  const pointOf = (entity) => {
    const what = kind(entity), own = native(entity);
    if (what === "BRepVertex") return { vertex: { corner: [], at: xyz(own.geometry), body: body(own.body) } };
    if (what === "SketchPoint") return { sketch: [idOf(own.parentSketch), drawn.get(idOf(own.parentSketch)).point(own)] };
    if (what !== "ConstructionPoint") cannot(`a point that is a ${words(what)}`);
    return own.component.originConstructionPoint.equals(own) ? { origin: "O" } : { feature: idOf(own) };
  };
  const curveOf = (entity) => {
    const what = kind(entity);
    if (what === "BRepEdge") return { edge: edge(entity) };
    if (!["SketchLine", "SketchArc", "SketchCircle"].includes(what)) cannot(`a curve that is a ${words(what)}`);
    const own = native(entity), from = idOf(own.parentSketch);
    return { curve: [from, drawn.get(from).curve(own)] };
  };
  const operation = (o) => {
    const all = F.FeatureOperations;
    const name = { new: all.NewBodyFeatureOperation, join: all.JoinFeatureOperation, cut: all.CutFeatureOperation, intersect: all.IntersectFeatureOperation };
    return Object.keys(name).find((n) => name[n] === o) ?? cannot("making a new component");
  };
  // Whether the feature that is read is suppressed, and what came on along with it to read it.
  let off = false, woken = [];
  // Fusion lists the bodies of every join, cut and intersection. The list of a join that met nothing is empty.
  // One that is suppressed along with something else can have a body on it that the document does not have now.
  const limited = (feature, operation) => {
    const bodies = operation === "new" ? undefined : read(feature, "participantBodies");
    if (operation !== "new" && off && (woken.length > 0 || list(bodies).length === 0)) return { unlisted: true };
    if (operation !== "new" && bodies === undefined) notes.push(`${feature.name}: the bodies it keeps to could not be read, so in the document it takes all it meets`);
    else if (["cut", "intersect"].includes(operation) && list(bodies).length === 0) notes.push(`${feature.name}: the bodies it keeps to are not there now, so the document does not have them`);
    return bodies === undefined ? {} : { bodies: list(bodies).map(body) };
  };
  const repeated = (feature) => {
    const all = list(feature.inputEntities), bodies = all.filter((e) => kind(e) === "BRepBody");
    if (bodies.length === all.length) return { bodies: bodies.map(body) };
    if (all.every((e) => kind(e) === "Occurrence" && kind(e.timelineObject.entity) === "Occurrence")) return { occurrences: all.map(idOf) };
    const odd = all.find((e) => !kind(e).endsWith("Feature"));
    if (bodies.length > 0 || odd !== undefined) cannot(`repeating a ${words(kind(odd ?? bodies[0]))}${bodies.length > 0 ? " along with features" : ""}`);
    // Those two move what the original made, wherever the copy comes.
    const how = read(feature, "patternComputeOption") ?? F.PatternComputeOptions.AdjustPatternCompute;
    if (how !== F.PatternComputeOptions.AdjustPatternCompute) cannot(`a ${words(kind(feature))} computed as ${how === F.PatternComputeOptions.IdenticalPatternCompute ? "identical" : "optimized"}`);
    return { features: all.map(idOf) };
  };

  // --- sketches -----------------------------------------------------------------------------------

  const RULES = {
    CoincidentConstraint: ["coincident", "point", "entity"], HorizontalConstraint: ["horizontal", "line"], VerticalConstraint: ["vertical", "line"],
    HorizontalPointsConstraint: ["levelpoints", "pointOne", "pointTwo"], VerticalPointsConstraint: ["plumbpoints", "pointOne", "pointTwo"],
    ParallelConstraint: ["parallel", "lineOne", "lineTwo"], PerpendicularConstraint: ["perpendicular", "lineOne", "lineTwo"],
    CollinearConstraint: ["collinear", "lineOne", "lineTwo"], TangentConstraint: ["tangent", "curveOne", "curveTwo"],
    EqualConstraint: ["equal", "curveOne", "curveTwo"], ConcentricConstraint: ["concentric", "entityOne", "entityTwo"],
    MidPointConstraint: ["midpoint", "point", "midPointCurve"], SymmetryConstraint: ["symmetry", "entityOne", "entityTwo", "symmetryLine"],
  };
  // The curves that are more than lines, circles and arcs, and what Mahito can hold them with.
  const FREE = { SketchEllipse: "ellipse", SketchEllipticalArc: "ellipsearc", SketchFittedSpline: "spline", SketchControlPointSpline: "controlspline", SketchFixedSpline: "controlspline" };
  const HELD = ["coincident", "concentric", "tangent", "symmetry", "midpoint"];
  const drawn = new Map();

  // Finds the id of an entity again. Most are alone where they are, and only the others have to be
  // compared with each other.
  const directory = () => {
    const at = new Map();
    return {
      add(key, entity, id) { at.set(key, [...(at.get(key) ?? []), [entity, id]]); },
      find(key, entity) {
        const here = at.get(key) ?? [];
        return (here.length === 1 ? here[0] : here.find(([other]) => other.equals(entity)))?.[1];
      },
    };
  };
  const through = (c) => list(kind(c) === "SketchFittedSpline" ? c.fitPoints : read(c, "controlPoints"));
  // A spline that came from a file has control points, which only its geometry tells.
  const bare = (c) => FREE[kind(c)] === "controlspline" && through(c).length === 0;
  const spot = (p) => `${Math.round(p.x * 1e6) + 0},${Math.round(p.y * 1e6) + 0}`;
  const shapeKey = (c) => {
    const what = kind(c);
    if (what === "SketchLine") return `line ${spot(c.startSketchPoint.geometry)} ${spot(c.endSketchPoint.geometry)}`;
    if (what === "SketchCircle") return `circle ${spot(c.centerSketchPoint.geometry)} ${Math.round(c.radius * 1e6)}`;
    if (what === "SketchArc") return `arc ${spot(c.centerSketchPoint.geometry)} ${spot(c.startSketchPoint.geometry)} ${spot(c.endSketchPoint.geometry)}`;
    if (what === "SketchEllipse") return `ellipse ${spot(c.centerSketchPoint.geometry)} ${spot(c.majorAxis)} ${Math.round(c.minorAxisRadius * 1e6)}`;
    if (what === "SketchEllipticalArc") return `ellipsearc ${[c.centerSketchPoint, c.startSketchPoint, c.endSketchPoint].map((p) => spot(p.geometry)).join(" ")}`;
    if (FREE[what]) return `${FREE[what]} ${(bare(c) ? [...c.geometry.controlPoints] : through(c).map((p) => p.geometry)).map(spot).join(" ")}`;
    return undefined;
  };

  // Whether a point is on a curve of a sketch, whose plane it may be off.
  const covers = (c, { x, y }) => {
    const flat = (p) => [p.geometry.x, p.geometry.y], near = 1e-5;
    if (kind(c) === "SketchLine") {
      const [a, b] = [flat(c.startSketchPoint), flat(c.endSketchPoint)];
      return Math.abs(far([x, y], a) + far([x, y], b) - far(a, b)) < near;
    }
    // One that turns right is looked at from behind.
    const way = kind(c) === "SketchEllipticalArc" && c.geometry.normal.z < 0 ? -1 : 1, whole = 2 * Math.PI;
    const middle = flat(c.centerSketchPoint), angle = ([px, py]) => way * Math.atan2(py - middle[1], px - middle[0]);
    if (kind(c).startsWith("SketchEllip")) {
      const { x: u, y: v } = c.majorAxis, [dx, dy] = [x - middle[0], y - middle[1]], long = Math.hypot(u, v) * c.majorAxisRadius;
      if (Math.abs(Math.hypot((dx * u + dy * v) / long, (dy * u - dx * v) / long * c.majorAxisRadius / c.minorAxisRadius) - 1) > near) return false;
    } else if (Math.abs(far([x, y], middle) - c.radius) > near) return false;
    if (kind(c) === "SketchCircle" || kind(c) === "SketchEllipse") return true;
    const start = angle(flat(c.startSketchPoint)), past = (a) => (((a - start) % whole) + whole) % whole;
    return past(angle([x, y])) <= past(angle(flat(c.endSketchPoint))) + near;
  };

  // Whether a spline in a sketch has the control points of an edge, whichever way it runs.
  const copies = (s, c, e) => {
    const here = [...c.geometry.controlPoints], there = [...read(e.geometry, "controlPoints") ?? []].map((p) => s.modelToSketchSpace(p));
    const same = (list) => list.length === here.length && here.every((p, i) => far([p.x, p.y], [list[i].x, list[i].y]) < 1e-5);
    return same(there) || same(there.reverse());
  };

  function sketch(component, s) {
    // A face it is on can only be asked for from before it, and what is in it only afterwards.
    s.timelineObject.rollTo(true);
    const plane = planeOf(component, s.referencePlane);
    s.timelineObject.rollTo(false);
    let next = 1;
    const seen = directory(), points = [], curves = [], constraints = [], dimensions = [], home = s.originPoint;
    const same = new Map(), all = list(s.sketchCurves);
    const point = (p) => { const id = seen.find(spot(p.geometry), p); return same.get(id) ?? id; }, curve = (c) => seen.find(shapeKey(c), c);
    for (const p of list(s.sketchPoints)) {
      const first = p.equals(home), id = first ? "p0" : `p${next++}`;
      const it = { id, at: [p.geometry.x, p.geometry.y] };
      if (first || p.isFixed) it.fixed = true;
      if (first) points.unshift(it); else points.push(it);
      seen.add(spot(p.geometry), p, id);
    }
    // Where a spline from a file meets another curve from there, a push cannot always make their ends one point, and
    // Fusion ties them.
    const ties = all.some(bare) ? list(s.geometricConstraints).filter((k) => kind(k) === "CoincidentConstraint") : [];
    const endsOf = (some) => new Set(some.flatMap((c) => [read(c, "startSketchPoint"), read(c, "endSketchPoint")]).filter(Boolean).map(point));
    const ends = endsOf(ties.length > 0 ? all.filter(bare) : []), held = endsOf(ties.length > 0 ? all.filter((c) => bare(c) || c.isFixed) : []);
    for (const k of ties) {
      if (kind(k.entity) !== "SketchPoint") continue;
      const [one, other] = [point(k.point), point(k.entity)].sort((a, b) => a.slice(1) - b.slice(1));
      if (one === other || !held.has(one) || !held.has(other) || !(ends.has(one) || ends.has(other))) continue;
      points.splice(points.findIndex((p) => p.id === other), 1);
      for (const [id, now] of same) if (now === other) same.set(id, one);
      same.set(other, one);
    }
    const pin = (id) => { const p = points.find((q) => q.id === id); if (p) p.fixed = true; };
    // What an ellipse is made of holds together by itself, and so does a spline with its tangent handles.
    const own = [], handles = new Map();
    const free = (it, c) => {
      const line = (l) => { if (curve(l) === undefined) take(l); return curve(l); };
      const flat = (p) => [p.geometry.x, p.geometry.y], less = (a, b) => [a[0] - b[0], a[1] - b[1]], cross = (a, b) => a[0] * b[1] - a[1] * b[0];
      if (it.shape === "ellipse") {
        const axes = [c.majorAxisLine, c.minorAxisLine], middle = flat(c.centerSketchPoint), { x, y } = c.majorAxis;
        if ((c.isReference || it.fixed) && axes.every((l) => l === null)) {
          it.minor = c.geometry.normal.z > 0 ? -c.minorAxisRadius : c.minorAxisRadius;
          const k = c.majorAxisRadius / Math.hypot(x, y), m = it.minor / Math.hypot(x, y);
          it.major = [x * k, y * k];
          it.ends = [[-x * k, -y * k], it.major, [-y * m, x * m], [y * m, -x * m]].map(([u, v]) => {
            const id = `p${next++}`;
            points.push({ id, at: [middle[0] + u, middle[1] + v], ...(it.projected ? {} : { fixed: true }) });
            return id;
          });
          return;
        }
        if (axes.some((l) => kind(l) !== "SketchLine")) cannot("an ellipse without its axes in a sketch");
        const [[a, b], [l, r]] = axes.map((l) => [l.startSketchPoint, l.endSketchPoint]);
        const [back, ahead] = far(flat(b), middle.map((v, i) => v + [x, y][i])) < far(flat(a), middle.map((v, i) => v + [x, y][i])) ? [a, b] : [b, a];
        it.major = less(flat(ahead), middle); it.minor = c.geometry.normal.z > 0 ? -c.minorAxisRadius : c.minorAxisRadius;
        it.ends = [back, ahead, ...(cross(it.major, less(flat(l), middle)) * it.minor > 0 ? [l, r] : [r, l])].map(point);
        own.push([[it.id, ...axes.map(line)], [it.centre, ...it.ends]]);
      } else if (it.shape === "ellipsearc") {
        const { normal, majorAxis: { x, y }, majorRadius: long, minorRadius, startAngle: from } = c.geometry, size = Math.hypot(x, y);
        it.major = [x * long / size, y * long / size]; it.minor = normal.z < 0 ? -minorRadius : minorRadius;
        // From its start it goes the way of the second axis.
        const first = [x, y].map((v, i) => flat(c.centerSketchPoint)[i] + v / size * long * Math.cos(from) + [-y, x][i] / size * it.minor * Math.sin(from));
        if (far(flat(c.endSketchPoint), first) < far(flat(c.startSketchPoint), first)) [it.start, it.end] = [it.end, it.start];
      } else if (bare(c)) {
        const [, at, degree, knots, , weights] = c.geometry.getData();
        if ((!it.projected && degree !== at.length - 1) || weights.some((w) => Math.abs(w - 1) > 1e-9)) cannot("a spline of several pieces or with weights that is held in place in a sketch");
        const more = ({ x, y }) => { const id = `p${next++}`; points.push({ id, at: [x, y], ...(it.projected ? {} : { fixed: true }) }); return id; };
        const inner = at.slice(1, -1).map(more), ends = ["startSketchPoint", "endSketchPoint"].map((name) => read(c, name));
        // One that closes by itself can be without ends. A push puts a fixed point there.
        const shut = () => points.find((p) => p.fixed && spot({ x: p.at[0], y: p.at[1] }) === spot(at[0]))?.id ?? more(at[0]);
        const [start, end] = ends.includes(undefined) ? Array(2).fill(shut()) : ends.map(point);
        it.points = [start, ...inner, end];
        it.control = at.map((p) => [p.x, p.y]); it.degree = degree;
        // Of one that runs on where it closes, Fusion leaves out the knots at its ends that only repeat.
        const [low, high] = [knots[0], knots.at(-1)], full = (t) => Array(degree + 1).fill(t);
        if (it.projected) it.knots = [...full(low), ...knots.filter((t) => t > low && t < high), ...full(high)]; else it.fixed = true;
      } else {
        const points = through(c), tried = (name, p) => { try { return c[name](p) ?? undefined; } catch { return undefined; } };
        it.points = points.map(point);
        it.control = [...c.geometry.controlPoints].map((p) => [p.x, p.y]);
        if (it.shape === "controlspline") { it.degree = c.degree; list(c.controlFrameLines).forEach(line); } else if (c.isClosed) it.closed = true;
        if (it.shape === "spline") points.forEach((p, i) => {
          const handle = tried("getTangentHandle", p);
          if (tried("getCurvatureHandle", p)) cannot("a spline with a curvature handle in a sketch");
          if (handle === undefined) return;
          if (c.isClosed || (i > 0 && i < points.length - 1)) cannot("a tangent handle anywhere but at an end of a spline");
          handles.set(line(handle), it.id);
          curves.find((l) => l.id === line(handle)).construction = true; // for no profile to have it in it
        });
      }
      if ((c.isReference || it.fixed) && !it.projected) [it.centre, it.start, it.end, ...(it.ends ?? it.points ?? [])].forEach(pin);
    };
    const take = (c) => {
      const key = shapeKey(c);
      if (key === undefined) cannot(`a ${words(kind(c)).replace("sketch ", "")} in a sketch`);
      const it = { id: `c${next++}`, shape: key.slice(0, key.indexOf(" ")) }, plain = FREE[kind(c)] === undefined;
      if (it.shape !== "line" && !it.shape.endsWith("spline")) it.centre = point(c.centerSketchPoint);
      if (it.shape === "circle") it.radius = c.radius;
      if (["line", "arc", "ellipsearc"].includes(it.shape)) { it.start = point(c.startSketchPoint); it.end = point(c.endSketchPoint); }
      // An arc runs to the left here, and to the right if it came from a file. So does such a circle.
      const turned = ["arc", "circle"].includes(it.shape) && c.geometry.normal.z < 0;
      if (turned && it.shape === "arc") [it.start, it.end] = [it.end, it.start];
      if (turned && !c.isReference) it.turned = true;
      if (c.isFixed && !c.isReference && !it.shape.endsWith("spline")) it.fixed = true;
      if (c.isConstruction) it.construction = true;
      if (c.isReference) {
        const from = read(c, "referencedEntity");
        // Edges of a face projected as a whole only tell the face.
        const source = kind(from) === "BRepFace" ? list(from.edges).find((e) => (kind(c) === "SketchFixedSpline" ? copies(s, c, e) : covers(c, s.modelToSketchSpace(e.pointOnEdge)))) : from;
        if ((plain || it.shape.startsWith("ellipse") || kind(c) === "SketchFixedSpline") && kind(source) === "BRepEdge") {
          it.projected = edge(source);
          if (source !== from) it.face = face(from);
        } else {
          [it.centre, it.start, it.end].forEach(pin);
          notes.push(`${s.name}: a projected curve is kept as a plain one that is held in place`);
        }
      }
      curves.push(it);
      seen.add(key, c, it.id);
      return () => {
        if (!plain) free(it, c);
        else if (it.fixed) [it.centre, it.start, it.end].forEach(pin);
      };
    };
    // Lines that belong to another curve are among the rest, but for the handles.
    all.map(take).forEach((rest) => rest());
    const entity = (e) => (kind(e) === "SketchPoint" ? point(e) : shapeKey(e) && curve(e));
    const shape = (id) => curves.find((c) => c.id === id)?.shape, bent = (id) => Object.values(FREE).includes(shape(id));
    // Whether Mahito can hold these with each other, where one of them is an ellipse or a spline.
    const holds = (rule, on) => {
      const those = on.filter(bent), spline = those.some((id) => shape(id) === "spline"), others = on.filter((id) => !bent(id)).map(shape);
      if (those.length === 0) return true;
      if (rule === "tangent") return those.length === 1 && shape(those[0]) !== "controlspline" && (!spline || others.every((o) => o === "line" || o === "arc"));
      return HELD.includes(rule);
    };
    const left = (what) => notes.push(`${s.name}: ${what} was left out`);
    for (const k of list(s.geometricConstraints)) {
      const what = kind(k);
      if (what === "PolygonConstraint") {
        const corners = list(k.points).map((p) => [point(p), p.geometry]), n = corners.length;
        const middle = [corners.reduce((sum, [, g]) => sum + g.x, 0) / n, corners.reduce((sum, [, g]) => sum + g.y, 0) / n];
        const turn = ([, g]) => Math.atan2(g.y - middle[1], g.x - middle[0]);
        constraints.push({ id: `k${next++}`, rule: "polygon", on: corners.sort((a, b) => turn(a) - turn(b)).map(([id]) => id) });
        continue;
      }
      const [rule, ...parts] = RULES[what] ?? [], on = parts.map((name) => read(k, name)).map((e) => e && entity(e));
      if (on[0] === on[1] && on[0] !== undefined) continue; // two ends that are one point here
      if (own.some(([of, points]) => rule === "coincident" && points.includes(on[0]) && of.includes(on[1]))) continue;
      const spline = rule === "midpoint" && handles.get(on[1]);
      if (spline) constraints.push({ id: `k${next++}`, rule: "handle", on: [...on, spline] });
      else if (rule === undefined || on.includes(undefined) || !holds(rule, on)) left(`a ${words(what)}`);
      else constraints.push({ id: `k${next++}`, rule, on });
    }
    for (const d of list(s.sketchDimensions)) {
      const what = kind(d), { x, y } = d.textPosition, text = [x, y];
      if (!d.isDriving) { left(`a dimension that only tells a size (${d.parameter.name})`); continue; }
      const [measure, ...parts] = {
        SketchLinearDimension: [["distance", "distancex", "distancey"][read(d, "orientation") ?? 0], "entityOne", "entityTwo"],
        SketchOffsetDimension: ["offset", "line", "entityTwo"], SketchRadialDimension: ["radius", "entity"],
        SketchDiameterDimension: ["diameter", "entity"], SketchAngularDimension: ["angle", "lineOne", "lineTwo"],
        SketchEllipseMajorRadiusDimension: ["majorradius", "ellipse"], SketchEllipseMinorRadiusDimension: ["minorradius", "ellipse"],
      }[what] ?? [];
      const on = parts.map((name) => read(d, name)).map((e) => e && entity(e));
      const told = measure !== undefined && !on.includes(undefined) && (!measure.startsWith("distance") || on.every((id) => id.startsWith("p"))) && (measure.endsWith("orradius") || !on.some(bent));
      if (told) dimensions.push({ value: quantity(d.parameter), measure, on, text });
      else left(`a ${words(what)} (${d.parameter.name})`);
    }
    drawn.set(idOf(s), { point, curve, sketch: s });
    const { origin: o, xDirection: xs, yDirection: ys } = s;
    return { type: "sketch", plane, points, curves, constraints, dimensions, next, frame: { o: xyz(o), x: xyz(xs), y: xyz(ys) } };
  }

  // --- features --------------------------------------------------------------------------------------

  const NONE = { name: "", expression: "0 deg", value: 0 };
  const taper = (p) => (p === undefined || p === null ? NONE : quantity(p));
  const extent = (f) => {
    const [one, two] = [read(f, "extentOne"), read(f, "extentTwo")].map((e) => [kind(e), e]);
    const known = (what) => ["DistanceExtentDefinition", "ThroughAllExtentDefinition"].includes(what);
    if (f.extentType === F.FeatureExtentTypes.SymmetricFeatureExtentType) {
      const { distance, taperAngle, isFullLength } = f.symmetricExtent;
      return { symmetric: { distance: quantity(distance), taper: taper(taperAngle), full: isFullLength } };
    }
    for (const [what] of f.hasTwoExtents ? [one, two] : [one]) if (!known(what)) cannot(`an extent that is a ${words(what)}`);
    const all = ([what]) => what === "ThroughAllExtentDefinition";
    if (!f.hasTwoExtents) {
      if (all(one)) return { all: { direction: read(one[1], "isPositiveDirection") === false ? "negative" : "positive" } };
      return { distance: { distance: quantity(one[1].distance), taper: taper(f.taperAngleOne) } };
    }
    if (all(one) && all(two)) return { all: { direction: "both" } };
    if (all(one) || all(two)) cannot("a distance on one side and through everything on the other");
    const side = (e, angle) => ({ distance: quantity(e[1].distance), taper: taper(angle) });
    return { sides: { one: side(one, f.taperAngleOne), two: side(two, f.taperAngleTwo) } };
  };

  const thread = (info, f) => {
    if (read(info, "isTapered")) cannot("a tapered thread");
    if (f.isModeled) cannot("a modelled thread");
    const it = { of: info.threadType, designation: info.threadDesignation, class: info.threadClass, left: !info.isRightHanded };
    return f.isFullLength ? it : { ...it, reach: { offset: quantity(f.threadOffset), length: quantity(f.threadLength) } };
  };

  // An axis square to a face only tells where it meets the face. It begins at its point, whatever that is.
  const pointAt = (component, p, on) => {
    const near = (q) => q.distanceTo(p) < 1e-6, inside = (s) => native(s).parentComponent.equals(component);
    const drawings = [...drawn.values()].map(({ sketch }) => sketch).filter(inside);
    return list(native(on).body.vertices).find((v) => near(v.geometry))
      ?? drawings.flatMap((s) => list(s.sketchPoints)).find((q) => near(native(q.parentSketch).sketchToModelSpace(q.geometry)))
      ?? list(component.constructionPoints).find((q) => near(q.geometry)) ?? cannot("an axis through a point that nothing marks");
  };
  // How far along a curve something is. It can be moved off that place there, or be told by a length.
  const onPath = (d) => {
    const path = list(d.path), off = read(d, "offset"), extra = typeof off === "number" ? off : off?.value ?? 0;
    if (path.length !== 1) cannot("a place on a path of several curves");
    if (d.distance.unit !== "" || (read(d, "toObject") ?? null) !== null) cannot("a place on a path that is not told by a part of its length");
    if (Math.abs(extra) > 1e-9) cannot("a place on a path with an offset");
    return { curve: curveOf(path[0].entity), at: quantity(d.distance) };
  };
  // By the class of a definition, which has the names Fusion gives what it was made from.
  const CONSTRUCTED = {
    PlaneOffsetThroughPoint: (d, { plane, point }) => ({ through: { plane: plane(d.planarEntity), point: point(d.point) } }),
    PlaneAtAngle: (d, { plane, axis }) => ({ angle: { line: axis(d.linearEntity), angle: quantity(d.angle), plane: plane(d.planarEntity) } }),
    PlaneAtAngleOnCurvedFace: (d) => ({ about: { face: face(d.curvedFace), angle: quantity(d.angle) } }),
    PlanePath: (d) => ({ across: onPath(d) }),
    PlaneMidplane: (d, { plane }) => ({ middle: { one: plane(d.planarEntityOne), two: plane(d.planarEntityTwo) } }),
    PlaneTangent: (d, { plane }) => ({ tangent: { face: face(d.tangentFace), angle: quantity(d.angle), plane: plane(d.planarEntity) } }),
    PlaneTangentAtPoint: (d, { point }) => ({ touching: { face: face(d.tangentFace), point: point(d.pointEntity) } }),
    PlaneThreePoints: (d, { point }) => ({ points: { one: point(d.pointEntityOne), two: point(d.pointEntityTwo), three: point(d.pointEntityThree) } }),
    PlaneTwoEdges: (d, { axis }) => ({ lines: { one: axis(d.linearEntityOne), two: axis(d.linearEntityTwo) } }),
    AxisCircularFace: (d) => ({ round: { face: face(d.circularFace) } }),
    AxisEdge: (d, { axis }) => ({ along: { line: axis(d.edgeEntity) } }),
    AxisTwoPoint: (d, { point }) => ({ between: { one: point(d.pointEntityOne), two: point(d.pointEntityTwo) } }),
    AxisTwoPlane: (d, { plane }) => ({ crossing: { one: plane(d.planarEntityOne), two: plane(d.planarEntityTwo) } }),
    AxisNormalToFaceAtPoint: (d, { point }) => ({ normal: { face: face(d.face), point: point(d.pointEntity) } }),
    AxisPerpendicularAtPoint: (d, { point }, component, f) => ({ normal: { face: face(d.face), point: point(pointAt(component, f.geometry.origin, d.face)), bare: true } }),
    PointPoint: (d, { point }) => ({ at: { point: point(d.pointEntity) } }),
    PointCenter: (d) => ({ centre: { curve: curveOf(d.circularEntity) } }),
    PointTwoEdges: (d, { axis }) => ({ meeting: { one: axis(d.edgeOne), two: axis(d.edgeTwo) } }),
    PointEdgePlane: (d, { plane, axis }) => ({ piercing: { line: axis(d.edge), plane: plane(d.plane) } }),
    PointPath: (d) => ({ part: onPath(d) }),
    PointThreePlanes: (d, { plane }) => ({ corner: { one: plane(d.planeOne), two: plane(d.planeTwo), three: plane(d.planeThree) } }),
  };
  const constructed = (component, f) => {
    const from = f.definition, what = kind(from), how = CONSTRUCTED[/^Construction(.*)Definition$/.exec(what)?.[1]];
    if (how === undefined) cannot(`a ${words(what)}`);
    const by = { plane: (entity) => planeOf(component, entity), axis: (entity) => axisOf(component, entity), point: pointOf };
    return { type: "datum", by: how(from, by, component, f) };
  };

  // Bodies that something is done to as a whole, and what divides one.
  const whole = (component, all) => list(all).map((b) => {
    if (kind(b) !== "BRepBody") cannot(`something done to a ${words(kind(b))} that Mahito only does to bodies`);
    if (native(b).parentComponent.id !== component.id) cannot("a body of another component");
    return body(b);
  });
  const cutter = (component, { splittingTool, isSplittingToolExtended }) => {
    const [tool, more] = Array.isArray(splittingTool) ? splittingTool : [splittingTool], what = kind(tool);
    if (more !== undefined) cannot("a split by several things");
    if (!isSplittingToolExtended && what !== "ConstructionPlane") cannot("a split by something that is not extended");
    if (["SketchLine", "SketchCircle"].includes(what)) return curveOf(tool);
    if (what === "BRepFace" && native(tool).geometry.surfaceType === C.SurfaceTypes.CylinderSurfaceType) return { round: face(tool) };
    if (!["BRepFace", "ConstructionPlane"].includes(what)) cannot(`a split by a ${words(what)}`);
    return { plane: planeOf(component, tool) };
  };

  const READ = {
    Sketch: sketch,
    ConstructionPlane(component, f) {
      const from = f.definition;
      if (kind(from) !== "ConstructionPlaneOffsetDefinition") return constructed(component, f);
      return { type: "plane", from: planeOf(component, from.planarEntity), offset: quantity(from.offset) };
    },
    ConstructionAxis: constructed,
    ConstructionPoint: constructed,
    ExtrudeFeature(component, f) {
      if (read(f, "isThinExtrude")) cannot("a thin extrusion");
      if (read(f, "isSolid") === false) cannot("an extrusion of a surface");
      const start = read(f, "startExtent");
      if (start !== undefined && kind(start) !== "ProfilePlaneStartDefinition") cannot("an extrusion that starts away from its sketch");
      const does = operation(f.operation);
      return { type: "extrude", profiles: profiles(f), joined: true, forward: true, operation: does, extent: extent(f), ...limited(f, does) };
    },
    RevolveFeature(component, f) {
      const turn = f.extentDefinition;
      if (kind(turn) !== "AngleExtentDefinition") cannot(`a revolution by a ${words(kind(turn))}`);
      if (read(f, "isSolid") === false) cannot("a revolved surface");
      const axis = axisOf(component, f.axis), does = operation(f.operation);
      return { type: "revolve", profiles: profiles(f), joined: true, axis, operation: does, angle: quantity(turn.angle), symmetric: turn.isSymmetric, forward: true, ...limited(f, does) };
    },
    SweepFeature(component, f) {
      if (read(f, "guideRail") !== undefined) cannot("a sweep with a guide rail");
      if (list(read(f, "guideSurfaces")).length > 0) cannot("a sweep with a guide surface");
      if (read(f, "isSolid") === false) cannot("a swept surface");
      for (const more of ["taper", "twist"]) if (Math.abs(read(f, `${more}Angle`)?.value ?? 0) > 1e-9) cannot(`a sweep with a ${more}`);
      const path = list(f.path).map(({ entity }) => curveOf(entity));
      const does = operation(f.operation), it = { type: "sweep", profiles: profiles(f), joined: true, forward: true, path, operation: does, ...limited(f, does) };
      // With the profile at an end of its path a sweep has one distance.
      const one = read(f, "distanceOne"), two = read(f, "distanceTwo");
      it.one = quantity(one ?? two);
      if (one && two) it.two = quantity(two);
      else if (read(one ?? two, "role") === "AgainstDistance") it.against = true;
      [it.twist, it.taper] = [taper(read(f, "twistAngle")), taper(read(f, "taperAngle"))];
      if (f.orientation === F.SweepOrientationTypes.ParallelOrientationType) it.parallel = true;
      return it;
    },
    LoftFeature(component, f) {
      if (read(f, "centerLineOrRails")?.count > 0) cannot("a loft with a rail or a centre line");
      if (read(f, "isSolid") === false) cannot("a lofted surface");
      if (["start", "end"].some((side) => (read(f, `${side}LoftEdgeAlignment`) ?? 0) !== 0)) cannot("a loft with aligned edges");
      const sections = list(f.loftSections).map((section) => {
        const from = section.entity, what = kind(from), end = read(section, "endCondition"), how = kind(end);
        const through = what === "BRepFace" ? { face: face(from) } : what === "SketchPoint" ? { point: [idOf(native(from).parentSketch), drawn.get(idOf(native(from).parentSketch)).point(native(from))] }
          : ["Profile", "ObjectCollection"].includes(what) || Array.isArray(from) ? { profiles: profiles({ profile: from }) } : cannot(`a loft through a ${words(what)}`);
        if (["nothing", "LoftFreeEndCondition", "LoftPointSharpEndCondition"].includes(how)) return { through };
        if (how === "LoftDirectionEndCondition") return { through, end: { kind: "direction", angle: quantity(end.angle), weight: quantity(end.weight) } };
        return how === "LoftPointTangentEndCondition" ? { through, end: { kind: "tangent", weight: quantity(end.weight) } } : cannot(`a loft with a ${words(how).replace("loft ", "")}`);
      });
      const does = operation(f.operation);
      return { type: "loft", sections, operation: does, ...(f.isClosed ? { closed: true } : {}), ...limited(f, does) };
    },
    HoleFeature(component, f) {
      const where = f.holePositionDefinition, how = f.extentDefinition;
      const it = { type: "hole", diameter: quantity(f.holeDiameter), tip: quantity(f.tipAngle), ...limited(f, "cut") };
      const at = (points) => { it.sketch = idOf(points[0].parentSketch); it.points = points.map(drawn.get(it.sketch).point); };
      // Without a second edge Fusion fails to say that there is none.
      const away = (n) => { const by = read(where, `edge${n}`); return by && { edge: edge(by), distance: quantity(where[`offset${n}`]) }; };
      const PLACED = {
        SketchPointHolePositionDefinition: () => at([where.sketchPoint]),
        SketchPointsHolePositionDefinition: () => at(list(where.sketchPoints)),
        PointHolePositionDefinition: () => { it.by = { point: { at: xyz(where.point) } }; },
        PlaneAndOffsetsHolePositionDefinition() {
          const one = away("One") ?? cannot("a hole beside an edge that is not there any more"), two = away("Two");
          it.by = { edges: { hint: { at: xyz(f.position) }, one, ...(two ? { two } : {}) } };
        },
        AtCenterHolePositionDefinition: () => { it.by = { centre: edge(where.centerEdge) }; },
        OnEdgeHolePositionDefinition() {
          it.by = { edge: { edge: edge(where.edge), part: ["start", "middle", "end"][where.position] } };
          const [from, to] = [where.edge.startVertex, where.edge.endVertex].map((v) => xyz(native(v).geometry));
          it.runs = to.map((v, i) => v - from[i]);
        },
      };
      (PLACED[kind(where)] ?? (() => cannot(`a hole placed by a ${words(kind(where))}`)))();
      if (it.by) {
        const { planarEntity: on } = where;
        if (kind(on) === "BRepFace" && !native(on).body.parentComponent.equals(component)) cannot("a hole in a face of another component");
        it.on = planeOf(component, on);
      }
      if (read(f, "isDefaultDirection") === false) it.turned = true;
      if (kind(how) === "DistanceExtentDefinition") it.depth = quantity(how.distance);
      else if (kind(how) === "OneSideToExtentDefinition") it.to = planeOf(component, how.toEntity);
      else if (!["AllExtentDefinition", "ThroughAllExtentDefinition"].includes(kind(how))) cannot(`a hole that ends at a ${words(kind(how))}`);
      const T = F.HoleTypes, tap = read(f, "holeTapType") ?? 0;
      if (tap === F.HoleTapTypes.ClearanceHoleTapType) notes.push(`${f.name}: it is kept as a plain hole, without the screw it is a clearance for`);
      else if (tap !== F.HoleTapTypes.SimpleHoleTapType) it.thread = { ...thread(f.tappedHoleInfo, f.thread), number: Number(/(\d*)$/.exec(f.thread.name)[1]) };
      if (f.holeType === T.CounterboreHoleType) it.head = { counterbore: { diameter: quantity(f.counterboreDiameter), depth: quantity(f.counterboreDepth) } };
      else if (f.holeType === T.CountersinkHoleType) it.head = { countersink: { diameter: quantity(f.countersinkDiameter), angle: quantity(f.countersinkAngle) } };
      return it;
    },
    ThreadFeature(component, f) {
      const faces = list(f.inputCylindricalFaces).map(native), info = f.threadInfo;
      if (faces.some((it) => !it.body.parentComponent.equals(component))) cannot("a thread on a face of another component");
      return {
        type: "thread", faces: faces.map(face), axes: faces.map(highEnd), thread: thread(info, f), inside: info.isInternal,
        end: f.threadLocation === F.ThreadLocations.LowEndThreadLocation ? "low" : "high",
      };
    },
    FilletFeature(component, f) {
      const sets = list(f.edgeSets).map((set) => {
        if (kind(set) !== "ConstantRadiusFilletEdgeSet") cannot(`a ${words(kind(set)).replace(" edge set", "")}`);
        return { edges: list(set.edges).map(edge), size: quantity(set.radius), chain: set.isTangentChain };
      });
      if (sets.length === 0) cannot("a fillet by rules or between faces");
      return { type: "fillet", sets };
    },
    ChamferFeature(component, f) {
      const sets = list(f.edgeSets).map((set) => {
        const what = kind(set), it = { edges: list(set.edges).map(edge), chain: set.isTangentChain };
        if (what === "EqualDistanceChamferEdgeSet") return { ...it, size: quantity(set.distance) };
        if (what !== "TwoDistancesChamferEdgeSet") cannot(`a ${words(what).replace(" edge set", "")}`);
        const [one, two] = read(set, "isFlipped") ? [set.distanceTwo, set.distanceOne] : [set.distanceOne, set.distanceTwo];
        return { ...it, size: quantity(one), second: quantity(two) };
      });
      return { type: "chamfer", sets };
    },
    ShellFeature(component, f) {
      if ((read(f, "outsideThickness")?.value ?? 0) !== 0) cannot("a shell that thickens outwards");
      const all = list(f.inputEntities), bodies = all.filter((e) => kind(e) === "BRepBody");
      const it = { type: "shell", faces: all.filter((e) => kind(e) === "BRepFace").map(face), thickness: quantity(f.insideThickness) };
      return bodies.length > 0 ? { ...it, bodies: bodies.map(body) } : it;
    },
    MoveFeature(component, f) {
      const d = f.definition, steps = () => ({ x: quantity(d.xDistance), y: quantity(d.yDistance), z: quantity(d.zDistance) });
      const line = (entity) => {
        if (kind(entity) === "BRepFace" || (kind(entity) === "BRepEdge" && entity.geometry.curveType !== C.Curve3DTypes.Line3DCurveType)) cannot("a move along or about something round");
        return axisOf(component, entity);
      };
      const level = () => {
        const all = d.isDesignSpace && component !== root && ids.get(component.id) !== "root" ? list(root.allOccurrencesByComponent(component)) : [];
        if (!all.every((o) => o.transform2.isEqualTo(C.Matrix3D.create()))) cannot("a move along the axes of the root in a component that stands elsewhere");
      };
      const by = {
        MoveFeatureFreeMoveDefinition: () => ({ free: d.transform.asArray() }),
        MoveFeatureTranslateXYZDefinition: () => { level(); return { steps: steps() }; },
        MoveFeatureTranslateAlongEntityDefinition: () => ({ along: { line: line(d.linearEntity), distance: quantity(d.distance) } }),
        MoveFeatureRotateDefinition: () => ({ turn: { axis: line(d.axisEntity), angle: quantity(d.angle) } }),
        MoveFeaturePointToPointDefinition: () => ({ onto: { from: pointOf(d.originPoint), to: pointOf(d.targetPoint) } }),
        MoveFeaturePointToPositionDefinition: () => { level(); return { place: { point: pointOf(d.point), ...steps() } }; },
      }[kind(d)] ?? cannot(`a move by a ${words(kind(d))}`);
      return { type: "whole", does: "move", bodies: whole(component, f.inputEntities), by: by() };
    },
    CopyPasteBody: (component, f) => ({ type: "whole", does: "copy", bodies: whole(component, f.sourceBody) }),
    RemoveFeature: (component, f) => ({ type: "whole", does: "remove", body: whole(component, [f.itemToRemove])[0] }),
    SplitBodyFeature: (component, f) => ({ type: "whole", does: "split", bodies: whole(component, f.splitBodies), by: cutter(component, f) }),
    SplitFaceFeature(component, f) {
      if (f.splitType !== 0) cannot("a face that is divided along a direction");
      return { type: "whole", does: "divide", faces: list(f.facesToSplit).map(face), by: cutter(component, f) };
    },
    ScaleFeature(component, f) {
      if (!f.isUniform) cannot("a scale that is not the same in every direction");
      return { type: "whole", does: "scale", bodies: whole(component, f.inputEntities), about: pointOf(f.point), factor: quantity(f.scaleFactor) };
    },
    CombineFeature: (component, f) => ({
      type: "combine", target: body(f.targetBody), tools: list(f.toolBodies).map(body), operation: operation(f.operation), keep: f.isKeepToolBodies,
    }),
    MirrorFeature(component, f) {
      return { type: "mirror", what: repeated(f), plane: planeOf(component, f.mirrorPlane), combine: read(f, "isCombine") === true };
    },
    RectangularPatternFeature(component, f) {
      const row = (axis, count, distance, symmetric) => {
        const runs = heading(native(axis));
        return { axis: axisOf(component, axis), count: quantity(count), distance: quantity(distance), way: runs ? { read: runs } : "fusion", symmetric: symmetric === true };
      };
      const it = { type: "rectangular", what: repeated(f), one: row(f.directionOneEntity, f.quantityOne, f.distanceOne, read(f, "isSymmetricInDirectionOne")) };
      const other = read(f, "directionTwoEntity");
      // Also of one: which way the first goes depends on it.
      if (other !== undefined) it.two = row(other, f.quantityTwo, f.distanceTwo, read(f, "isSymmetricInDirectionTwo"));
      else if (read(f, "quantityTwo")?.value >= 1.5) cannot("a pattern with a second direction that has no axis");
      const out = list(read(f, "suppressedElementsIds")), many = (count) => Math.max(1, Math.round(count?.value ?? 1)), n = many(f.quantityOne);
      const before = (row, count) => (row?.symmetric ? Math.floor((count - 1) / 2) : 0);
      if (out.length > 0) it.without = out.map((id) => [id % n - before(it.one, n), Math.floor(id / n) - before(it.two, many(read(f, "quantityTwo")))]);
      it.whole = f.patternDistanceType === F.PatternDistanceType.ExtentPatternDistanceType;
      return it;
    },
    PathPatternFeature(component, f) {
      if (list(read(f, "suppressedElementsIds")).length > 0) cannot("a pattern with some of its elements left out");
      const path = list(f.path).map(({ entity }) => curveOf(entity)), what = repeated(f), begins = read(f, "startPoint") ?? 0;
      const it = { type: "along", what, path, count: quantity(f.quantity), distance: quantity(f.distance), whole: f.patternDistanceType === F.PatternDistanceType.ExtentPatternDistanceType, symmetric: read(f, "isSymmetric") === true, turned: read(f, "isOrientationAlongPath") === true };
      if (begins === 0) return it;
      if (!f.path.isClosed || what.occurrences) cannot("a pattern that begins further along its path");
      // Of a closed one Fusion finds where it begins by itself, and only its copies tell whether it was given another.
      f.timelineObject.rollTo(false);
      const makes = list(f.bodies).map(body);
      f.timelineObject.rollTo(true);
      return { ...it, copies: makes };
    },
    CircularPatternFeature(component, f) {
      const it = { type: "circular", what: repeated(f), axis: axisOf(component, f.axis), count: quantity(f.quantity), angle: quantity(f.totalAngle), symmetric: f.isSymmetric };
      const out = list(read(f, "suppressedElementsIds")), before = f.isSymmetric ? Math.floor(Math.round(f.quantity.value) / 2) : 0;
      if (out.length > 0) it.without = out.map((id) => id - before);
      return it.axis.face ? { ...it, way: xyz(native(f.axis).geometry.axis) } : it;
    },
    Occurrence(component, f) {
      if (read(f, "isReferencedComponent")) cannot("a component linked from another file");
      const own = f.component;
      if (!ids.has(own.id)) {
        ids.set(own.id, `c${components.length}`);
        components.push({ id: `c${components.length}`, name: own.name });
      }
      return {
        type: "occurrence", places: ids.get(own.id), number: Number(/:(\d+)$/.exec(f.name)?.[1] ?? 1),
        transform: f.initialTransform.asArray(), grounded: f.isGroundToParent, stands: stood.get(idOf(f)),
      };
    },
    Joint(component, f) {
      const end = (geometry, occurrence) => {
        if (kind(geometry) !== "JointGeometry") cannot(`a joint on a ${words(kind(geometry))}`);
        const on = geometry.entityOne, what = kind(on), point = ["BRepVertex", "ConstructionPoint"].includes(what);
        if (!point && (geometry.keyPointType !== F.JointKeyPointTypes.CenterKeyPoint || !["BRepFace", "BRepEdge"].includes(what))) cannot("a joint on anything but a point or the centre of a flat face or a round edge");
        const it = point ? { on: { point: pointOf(on) } } : what === "BRepFace" ? { on: { face: face(on) }, centred: true } : { on: { edge: edge(on) } };
        if (read(occurrence, "assemblyContext") !== undefined) cannot("a joint to a part inside a subassembly");
        if (kind(occurrence) === "Occurrence" && kind(occurrence.timelineObject.entity) !== "Occurrence") cannot("a joint to a part that a pattern made");
        return kind(occurrence) === "Occurrence" ? { occurrence: idOf(occurrence), ...it } : it;
      };
      for (const more of ["offsetX", "offsetY", "angleX", "angleY"]) if (Math.abs(read(f, more)?.value ?? 0) > 1e-9) cannot("a joint with more than one offset or angle");
      const motion = f.jointMotion, T = F.JointTypes, axis = (direction) => ["X", "Y", "Z"][direction] ?? cannot("a joint along an axis of its own");
      const how = motion.jointType === T.RigidJointType ? { kind: "rigid" }
        : motion.jointType === T.RevoluteJointType ? { kind: "revolute", axis: axis(motion.rotationAxis), value: turned.get(idOf(f)) ?? motion.rotationValue }
          : motion.jointType === T.SliderJointType ? { kind: "slider", axis: axis(motion.slideDirection), value: turned.get(idOf(f)) ?? motion.slideValue }
            : cannot(`a ${words(kind(motion)).replace(" joint motion", "")} joint`);
      const limits = read(motion, how.kind === "slider" ? "slideLimits" : "rotationLimits");
      if (["isMinimumValueEnabled", "isMaximumValueEnabled", "isRestValueEnabled"].some((on) => read(limits, on))) jointsWithLimits.push(f.name);
      return {
        type: "joint", one: end(f.geometryOrOriginOne, f.occurrenceOne), two: end(f.geometryOrOriginTwo, f.occurrenceTwo),
        motion: how, offset: quantity(f.offset), angle: quantity(f.angle), flip: f.isFlipped, carries: true,
      };
    },
  };

  const sheet = sheets({ read, kind, list, xyz, far, native, cannot, quantity, face, edge, profile, idOf, drawn });
  Object.assign(READ, sheet.READ);

  // --- the document ------------------------------------------------------------------------------------

  const LENGTHS = ["mm", "cm", "m", "in", "ft"], parameters = [];
  for (const p of list(design.userParameters)) {
    const how = p.unit === "" ? "scalar" : ["deg", "rad"].includes(p.unit) ? "angle" : LENGTHS.includes(p.unit) ? "length" : undefined;
    if (how === undefined || typeof read(p, "value") !== "number") { notes.push(`The parameter ${p.name} (${p.unit}) is of a kind Mahito does not have, and was left out`); continue; }
    parameters.push({ ...quantity(p), kind: how, ...(p.comment ? { comment: p.comment } : {}) });
  }

  // Fusion suppresses a feature along with what it is made on or a body on its list, and says the same of both.
  const asleep = Array.from({ length: end }, (_, i) => i).filter((i) => timeline.item(i).isSuppressed);
  // What nothing is said of is Mahito's steel, and only another material has to be read.
  const dense = (m) => read(read(m, "materialProperties")?.itemById("structural_Density"), "value");
  const several = list(read(design, "materials")).some((m) => m.name !== "Steel" || Math.abs(dense(m) - 7850) > 0.01);
  const sleeping = [], ending = [];
  // What makes a feature of these keeps every body there is.
  const KEEPS = ["sketch", "plane", "occurrence", "joint", "thread", "fillet", "chamfer", "sheet"];
  const full = (component) => list(component.bRepBodies).filter((b) => b.faces.count > 0);
  // Right after a refold Fusion can show the part on its other side until it computes again. That undoes what joints
  // were driven to, so those are read before it. All this is taken back when the pull is done.
  const turned = new Map(), items = Array.from({ length: end }, (_, i) => read(timeline.item(i), "entity"));
  items.forEach((entity, i) => { if (kind(entity) === "Occurrence" && entity.sourceComponent.equals(root)) stood.set(`f${i + 1}`, read(entity, "transform2")?.asArray()); });
  if (items.some((entity) => kind(entity) === "RefoldFeature")) {
    items.forEach((entity, i) => { if (kind(entity) === "Joint") turned.set(`f${i + 1}`, read(entity.jointMotion, "rotationValue") ?? read(entity.jointMotion, "slideValue")); });
    design.computeAll();
  }
  const steps = [], parts = [], repeats = [], called = (item) => read(item.entity, "name") ?? item.name;
  // What was pinned or let go since the last step. Fusion only lets parts in the root itself be asked.
  const pins = () => {
    for (const [step, part] of parts) {
      const was = step.pins?.at(-1), after = steps.at(-1).id;
      if ((read(part, "isGrounded") ?? was?.on ?? false) === (was?.on ?? false)) continue;
      if (was?.after === after) step.pins.pop();
      else (step.pins ??= []).push({ after, on: !was?.on });
    }
  };
  // When the timeline goes on over an unfold, Fusion tells of a body what it told of the folded one, if it was asked.
  // By way of the beginning it forgets that.
  let unrolled = false;
  for (let i = 0; i < end; i += 1) {
    const item = timeline.item(i), what = kind(item.entity);
    [off, woken] = [asleep.includes(i), []];
    // Anything but an occurrence is read in its own component, not as seen in the assembly.
    const entity = what === "Occurrence" ? item.entity : native(item.entity);
    const name = called(item);
    try {
      if (READ[what] === undefined) cannot(`a ${words(what).replace(" feature", "")}`);
      if (off) {
        timeline.markerPosition = i;
        // This brings back what it was suppressed along with, which would stay when it is suppressed again.
        item.isSuppressed = false;
        woken = asleep.filter((k) => k < i && !timeline.item(k).isSuppressed);
      }
      const unrolls = [i, ...woken].some((k) => kind(items[k]) === "UnfoldFeature");
      if (unrolled || unrolls) timeline.moveToBeginning();
      unrolled = unrolls;
      // What a feature is made from can only be seen from just before it.
      item.rollTo(what !== "Occurrence");
      if (what !== "Occurrence") pins();
      const component = what === "Occurrence" ? entity.sourceComponent : what.startsWith("Construction") ? entity.component : entity.parentComponent;
      const it = READ[what](component, entity);
      // `Pin1` and `Unpin2` show as the occurrence they are about, which is there already.
      const known = what === "Occurrence" && steps.some((step) => step.places === it.places && step.number === it.number);
      if (!known) steps.push({ id: `f${i + 1}`, name, component: ids.get(component.id), ...(off ? { suppressed: true } : {}), ...(woken.length > 0 ? { along: called(timeline.item(woken[0])) } : {}), ...it });
      if (what === "Occurrence" && !known) parts.push([steps.at(-1), entity]);
      // Which parts a pattern repeats can only be asked for from here too.
      if (it.what?.occurrences) repeats.push([name, i, component, list(entity.inputEntities)]);
      if (!off && several && it.operation !== "new" && !KEEPS.includes(it.type)) {
        // A body that it joins into another or takes away can only be seen before it. A copy can go the same way at
        // once, and is then of what the original is.
        const named = (bodies) => bodies.map((b) => b.name), before = named(full(component));
        const copied = it.what?.features ? list(entity.inputEntities).flatMap((e) => named(list(read(e, "bodies")))) : [];
        item.rollTo(false);
        const after = named(full(component)), told = before.filter((name) => copied.includes(name) || !after.includes(name));
        if (told.length > 0) {
          item.rollTo(true);
          for (const b of full(component)) if (told.includes(b.name)) ending.push([steps.at(-1), { ...body(b), name: b.name }, read(native(b), "material")]);
        }
      }
      if (off && several) {
        // What it makes has its material only while it is there.
        item.rollTo(false);
        const made = list(read(entity, "bodies")), copied = list(read(entity, "inputEntities")).flatMap((e) => (kind(e) === "BRepBody" ? [e] : list(read(e, "bodies"))));
        const from = [...made, ...copied].map((b) => b.name);
        for (const b of made) sleeping.push({ component: ids.get(component.id), name: b.name, of: read(native(b), "material"), from });
        item.rollTo(what !== "Occurrence");
      }
      for (const k of off ? [...woken, i] : []) if (!timeline.item(k).isSuppressed) timeline.item(k).isSuppressed = true;
      if (what === "Occurrence") pins();
    } catch (e) {
      const why = /^(?:Error: )?beyond:(.*)$/s.exec(e.message)?.[1];
      beyond.push(`${name}: ${why ?? `could not be read (${e.message})`}`);
    }
  }
  if (unrolled) timeline.moveToBeginning();
  timeline.markerPosition = end;
  pins();
  // A copy keeps what it was given when it was made, whatever its original is given later.
  for (const [name, i, component, from] of repeats) {
    const as = (o) => (e) => e.component.id === o.component.id && e.isGroundToParent === o.isGroundToParent;
    const made = list(component.occurrences).filter((o) => read(o, "timelineObject")?.index === i);
    if (!made.every((o) => from.some(as(o)))) beyond.push(`${name}: copies that are not grounded to their parent as their original is`);
  }
  if (end < timeline.count) notes.push("The timeline is rolled back; what comes after the marker was left out");

  const inside = list(design.allComponents).filter((c) => ids.has(c.id));
  const standing = inside.flatMap((c) => list(c.bRepBodies).filter((b) => b.faces.count > 0));
  const noted = (of, name) => read(read(of, "attributes")?.itemByName("Mahito", name), "value") ?? null;
  for (const c of inside) {
    try {
      const told = JSON.parse(noted(c, "rule")), rule = sheet.ruleOf(c) ?? (told && sheet.noted(told));
      if (told && !rule) notes.push(`${c.name}: the sheet metal rule ${told.name} was left out, as a parameter it goes by is not in the design any more`);
      if (rule) components.find((known) => known.id === ids.get(c.id)).rule = rule;
    } catch (e) {
      beyond.push(`${c.name}: ${/beyond:(.*)$/s.exec(e.message)?.[1] ?? `its sheet metal rule could not be read (${e.message})`}`);
    }
  }
  // Only the name and the density of a material count here. Two can have one name there, but not here.
  const materials = [], entered = new Map();
  const material = (m) => {
    const value = dense(m);
    if (!(value > 0)) return undefined;
    const density = `${Number(value.toPrecision(12))} kg/m^3`, key = `${m.name} ${density}`;
    if (!entered.has(key)) {
      const taken = (name) => materials.some((other) => other.name === name);
      let name = m.name;
      for (let n = 1; taken(name); n += 1) name = `${m.name} (${n})`;
      if (name !== m.name) notes.push(`${m.name}: there are two such materials, and the one of ${density} is called ${name}`);
      materials.push({ name, density });
      entered.set(key, name);
    }
    return entered.get(key);
  };
  const made = (it, m) => {
    const of = material(m);
    if (of === undefined) beyond.push(`${it.name}: a material without a density${m ? `, ${m.name}` : ""}`);
    return { ...it, material: of };
  };
  const bodies = standing.map((b) => made({ ...body(b), name: b.name }, read(native(b), "material")));
  for (const [step, it, m] of ending) (step.ends ??= []).push(made(it, m));
  // Fusion does not tell what a component was given for new bodies, but the push that made it did.
  const owned = list(read(design, "materials"));
  for (const c of inside) {
    const name = noted(c, "material"), found = owned.find((m) => m.name === name), of = found && material(found);
    if (!name) continue;
    if (!of) {
      const why = found ? "has no density above zero" : "is not in the design any more";
      notes.push(`${c.name}: new bodies in it were to be of ${name}, which ${why}`);
      continue;
    }
    const id = ids.get(c.id), own = bodies.filter((b) => b.component === id);
    components.find((known) => known.id === id).material = of;
    if (own.length > 0 && own.every((b) => b.material !== of)) notes.push(`${c.name}: none of its bodies is of ${of}, but new ones will be, as when it was pushed`);
  }
  // A body that is not there now will be of what it is cut or copied from, or of what its component was given.
  for (const { component, name, of, from } of sleeping) {
    const there = bodies.filter((b) => b.component === component);
    if (there.some((b) => b.name === name)) continue;
    const sources = there.filter((b) => from.includes(b.name)).map((b) => b.material);
    const next = sources.length > 0 ? sources : [components.find((c) => c.id === component).material];
    const same = next.every((other) => (other === undefined ? Math.abs(dense(of) - 7850) < 0.01 : material(of) === other));
    if (!same) notes.push(`${name}: it is suppressed, and that it is made of ${read(of, "name") ?? "nothing"} was left out`);
  }
  // Also what nothing is made of.
  for (const m of owned) {
    if (material(m) === undefined) notes.push(`${m.name}: nothing is made of this material and it has no density, so it was left out`);
  }
  if (jointsWithLimits.length > 0) {
    const whose = jointsWithLimits.length > 1 ? "their limits or rest positions" : "its limits or rest position";
    notes.push(`${jointsWithLimits.join(", ")}: ${whose} were left out`);
  }
  const units = design.fusionUnitsManager.defaultLengthUnits;
  const stamp = noted(design, "document") && { document: noted(design, "document"), content: noted(design, "content") };
  return {
    outline: { mahito: 1, name: root.name, units: LENGTHS.includes(units) ? units : "mm", parameters, components, rules: sheet.rules, timeline: steps, materials, bodies },
    design: root.id, notes, beyond, ...(stamp ? { stamp } : {}),
  };
}
