// Rebuilds a Mahito document in another program's design, feature by feature, so that what
// arrives is a timeline a person can go on editing: sketches with their constraints, features
// with their expressions, and the parameters by the names they have in the document.
//
// `outline` is the document with every body, face, edge and profile told by where it is. `sheet.js` makes sheet metal.
({ outline, stamp }, S, { read, list, xyz, heading, highEnd }, sheets) => {
  const C = adsk.core, F = adsk.fusion, OPS = F.FeatureOperations;
  const notes = [], later = [], driven = [], rounded = [], done = new Map(), sketches = new Map(), components = new Map([["root", root]]);

  // --- small mathematics ---------------------------------------------------------------------

  const add = (a, b, k = 1) => a.map((v, i) => v + b[i] * k);
  const dot = (a, b) => a.reduce((sum, v, i) => sum + v * b[i], 0);
  const size = (a) => Math.sqrt(dot(a, a));
  const unit = (a) => a.map((v) => v / size(a));
  const far = (a, b) => size(add(a, b, -1));

  // --- parameters ------------------------------------------------------------------------------

  const quantities = [];
  JSON.stringify(outline.timeline, (_, v) => {
    if (v !== null && typeof v === "object" && "expression" in v) quantities.push(v);
    return v;
  });
  const every = new Set([...(outline.parameters ?? []), ...quantities].map((q) => q.name)), known = new Set();
  const words = (text) => text.match(/[\p{L}_][\p{L}\p{N}_]*/gu) ?? [];
  // Whether everything an expression names is there already.
  const ready = (text) => words(text).every((word) => !every.has(word) || known.has(word));
  const amount = (q) => (ready(q.expression) ? C.ValueInput.createByString(q.expression) : C.ValueInput.createByReal(q.value));
  let spare = Math.max(0, ...[...every].map((n) => Number(/^d(\d+)$/.exec(n)?.[1] ?? 0)));
  const vacate = (name) => {
    const holder = design.allParameters.itemByName(name);
    if (holder === null) return;
    do spare += 1; while (design.allParameters.itemByName(`d${spare}`) !== null);
    holder.name = `d${spare}`;
  };
  // Gives a dimension the name it has in the document, and its expression if it could not have that yet.
  const christen = (parameter, q, exact = true) => {
    if (q.name === undefined) return;
    if (parameter.name !== q.name) {
      vacate(q.name);
      parameter.name = q.name;
    }
    known.add(q.name);
    if (!ready(q.expression)) later.push([parameter, q.expression]);
    else if (!exact) parameter.expression = q.expression;
  };

  const kinds = { length: outline.units, angle: "deg", scalar: "" };
  for (const p of outline.parameters ?? []) {
    const made = design.userParameters.add(p.name, amount(p), kinds[p.kind], p.comment ?? "");
    if (!ready(p.expression)) later.push([made, p.expression]);
    known.add(p.name);
  }

  // The distance or angle of a pattern that goes the other way there. What else uses its name still means the same:
  // then a parameter has the name, and this is less that.
  const reversed = (told, q, units) => {
    if (![...(outline.parameters ?? []), ...quantities].some((other) => words(other.expression).includes(q.name))) {
      notes.push(told);
      return { ...q, expression: `-(${q.expression})`, value: -q.value };
    }
    notes.push(`${told}. '${q.name}' is a parameter there, as more is made with it`);
    vacate(q.name);
    const made = design.userParameters.add(q.name, amount(q), units, "");
    if (!ready(q.expression)) later.push([made, q.expression]);
    known.add(q.name);
    return { expression: `-${q.name}`, value: -q.value };
  };

  const isZero = (q) => Number(q.expression.replace(/ \w+$/, "")) === 0;

  // --- finding things by where they are ----------------------------------------------------------

  const missing = (component, what) => Object.assign(new Error(`there is no ${what}`), { component });
  // Where something is missing among sheet metal, Fusion made that otherwise.
  const blame = ({ component, message }, what) => {
    if (!outline.timeline.some((f) => f.type === "sheet" && f.component === component && done.has(f.id))) return;
    S("fail", "FUSION_ERROR", `Fusion ${app.version} makes another shape of this sheet metal than Mahito does.`, `${what}: ${message}.`);
  };
  // A cut that takes all of a body away leaves an empty one.
  const standing = (component) => components.get(component).bRepBodies.toArray().filter((b) => b.faces.count > 0);
  const bodyAt = ({ component, centre, volume, nth = 0 }) => {
    // At the accuracy Fusion takes by itself, a body can be off by several per cent.
    const miss = (b) => {
      const props = b.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy);
      return far(xyz(props.centerOfMass), centre) + Math.cbrt(Math.abs(props.volume - volume)) * 1e-3;
    };
    const all = standing(component).map((b) => [miss(b), b]), least = Math.min(...all.map(([m]) => m));
    // A copy that was not moved lies in what it was copied from, and comes after it.
    const same = all.filter(([m]) => m < least + 1e-6), found = same[Math.min(nth, same.length - 1)];
    if (found === undefined || found[0] > 1e-2) throw missing(component, `body around (${centre.map((v) => (v * 10).toFixed(3))}) mm`);
    return found[1];
  };
  const spot = (kind) => ({ body, at }) => {
    const what = `${kind.toLowerCase()} at (${at.map((v) => (v * 10).toFixed(3))}) mm`;
    // Of something suppressed it can be gone here as well.
    if (body === undefined) throw new Error(`there is no ${what}`);
    const owner = bodyAt(body), near = components.get(body.component);
    const hits = near.findBRepUsingPoint(point(...at), F.BRepEntityTypes[`BRep${kind}EntityType`], 1e-4, false);
    const own = hits.toArray().filter((e) => e.body.equals(owner));
    if (own.length === 0) throw missing(body.component, what);
    if (kind === "Face" || own.length === 1) return own[0];
    return own.sort((a, b) => far(xyz(a.pointOnEdge), at) - far(xyz(b.pointOnEdge), at))[0];
  };
  const faceAt = spot("Face"), edgeAt = spot("Edge");
  const cornerAt = ({ body, at }) => {
    const found = bodyAt(body).vertices.toArray().find((v) => far(xyz(v.geometry), at) < 1e-4);
    if (found === undefined) throw missing(body.component, `corner at (${at.map((v) => (v * 10).toFixed(3))}) mm`);
    return found;
  };
  // The first occurrence of a component that is met from the root down, seen from there. The root itself has none.
  const meet = (id, within = "root", above = null) => {
    for (const f of outline.timeline) {
      if (f.type !== "occurrence" || f.component !== within || !done.has(f.id)) continue;
      const own = done.get(f.id), seen = above === null ? own : own.createForAssemblyContext(above);
      const found = f.places === id ? { id: f.id, seen } : meet(id, f.places, seen);
      if (found !== null) return found;
    }
    return null;
  };
  const firstOf = (id) => meet(id)?.seen ?? null;
  const stands = (id) => firstOf(id)?.transform2 ?? C.Matrix3D.create();
  const inverse = (m) => { const out = m.copy(); out.invert(); return out; };
  // Rolling the timeline back undoes what joints were driven to.
  const forward = () => { design.timeline.moveToEnd(); for (const drive of driven) drive(); };
  // Mahito's own modeller, which the tests push to, cuts a component where it is and needs neither of the two after this.
  const mahito = !("snapshots" in design);
  // Undoes what joints were driven to and parts were moved for. In Fusion that also takes off each pin that was set since.
  const back = () => { if (!mahito && design.snapshots.hasPendingSnapshot) design.snapshots.revertPendingSnapshot(); };
  // When a component also stands in a part that is older than it, a cut finds no body in it unless what it is cut with is
  // seen in the occurrence that is met first.
  const inFirst = (id, it) => {
    const first = meet(id), oldest = outline.timeline.find((f) => f.type === "occurrence" && f.places === id && done.has(f.id));
    return mahito || first === null || first.id === oldest.id ? it : it.createForAssemblyContext(first.seen);
  };
  // Away from the origin Fusion finds nothing to cut through all, so the component goes there for that. Once the feature is
  // made Fusion puts back only what is grounded to its parent.
  const atOrigin = (id, make) => {
    const first = firstOf(id), origin = C.Matrix3D.create();
    if (mahito || first === null || first.transform2.isEqualTo(origin)) return make();
    first.transform2 = origin;
    const made = make();
    back();
    forward();
    return made;
  };
  const product = (...all) => all.reduceRight((inner, m) => { const out = inner.copy(); out.transformBy(m); return out; });
  const profileAt = ({ sketch, centre, area }) => {
    const { sketch: drawing } = sketches.get(sketch);
    const miss = (p) => {
      const props = p.areaProperties(F.CalculationAccuracy.HighCalculationAccuracy);
      return far(xyz(drawing.sketchToModelSpace(props.centroid)), centre) + Math.sqrt(Math.abs(props.area - area));
    };
    const found = drawing.profiles.toArray().map((p) => [miss(p), p]).sort((a, b) => a[0] - b[0])[0];
    if (found === undefined || found[0] > 0.05 * Math.sqrt(area)) throw missing(outline.timeline.find((f) => f.id === sketch).component, `profile of ${(area * 100).toFixed(3)} mm²`);
    return found[1];
  };
  const planeOf = (component, ref) => {
    if (ref.origin) return component[{ XY: "xYConstructionPlane", XZ: "xZConstructionPlane", YZ: "yZConstructionPlane" }[ref.origin]];
    return ref.feature ? done.get(ref.feature) : faceAt(ref.face);
  };
  const axisOf = (component, ref) => {
    if (ref.origin) return component[{ X: "xConstructionAxis", Y: "yConstructionAxis", Z: "zConstructionAxis" }[ref.origin]];
    if (ref.line) return sketches.get(ref.line[0]).lines.get(ref.line[1]);
    if (ref.feature) return done.get(ref.feature);
    return ref.edge ? edgeAt(ref.edge) : faceAt(ref.face);
  };
  // Whether an edge runs the other way here than in the document, of which `ref` is told. In one of up to 0.1.4 many
  // do, and in any the few that Mahito has no rule for.
  const straight = (edge) => edge.geometry.curveType === C.Curve3DTypes.Line3DCurveType;
  const otherwise = (edge, ref) => {
    const [from, to] = straight(edge) ? [edge.startVertex, edge.endVertex].map((v) => xyz(v.geometry)) : [[0, 0, 0], xyz(edge.geometry.normal)];
    return dot(to.map((v, i) => v - from[i]), ref.runs) < 0;
  };
  const pointOf = (component, ref) => {
    if (ref.origin) return component.originConstructionPoint;
    if (ref.sketch) return sketches.get(ref.sketch[0]).points.get(ref.sketch[1]);
    return ref.feature ? done.get(ref.feature) : cornerAt(ref.vertex);
  };
  const curveOf = ({ curve, edge }) => (curve ? sketches.get(curve[0]).curves.get(curve[1]) : edgeAt(edge));
  const pathOf = (component, refs) => component.features.createPath(refs.length === 1 ? curveOf(refs[0]) : collection(refs.map(curveOf)), false);
  const profiles = (f) => {
    const all = f.profiles.map((p) => inFirst(f.component, profileAt(p)));
    return all.length === 1 ? all[0] : collection(all);
  };
  const operation = (name) => OPS[{ new: "NewBody", join: "Join", cut: "Cut", intersect: "Intersect" }[name] + "FeatureOperation"];
  const repeated = (what) => collection(what.bodies ? what.bodies.map(bodyAt) : (what.features ?? what.occurrences).map((id) => done.get(id)));

  // --- sketches ------------------------------------------------------------------------------

  const RULES = {
    coincident: "Coincident", horizontal: "Horizontal", vertical: "Vertical", levelpoints: "HorizontalPoints", plumbpoints: "VerticalPoints",
    parallel: "Parallel", perpendicular: "Perpendicular", collinear: "Collinear", tangent: "Tangent", equal: "Equal",
    concentric: "Concentric", midpoint: "MidPoint", symmetry: "Symmetry",
  };
  // The lines that come with a curve, as pairs of their ends: the axes of an ellipse and the frame of a spline.
  // A spline that came from a file has none.
  const comesWith = (c) => (c.shape === "ellipse" ? [c.ends.slice(0, 2), c.ends.slice(2)]
    : c.shape === "controlspline" && !c.fixed ? c.points.slice(1).map((p, i) => [c.points[i], p]) : []);
  const TURNED = { Horizontal: "Vertical", Vertical: "Horizontal", HorizontalPoints: "VerticalPoints", VerticalPoints: "HorizontalPoints" };

  function draw(component, f) {
    const plane = planeOf(component, f.plane), sketch = component.sketches.addWithoutEdges(plane);
    const { o, x, y } = f.frame, at = (p) => sketch.modelToSketchSpace(point(...add(add(o, x, p[0]), y, p[1])));
    const zero = at([0, 0]), right = add(xyz(at([1, 0])), xyz(zero), -1), up = add(xyz(at([0, 1])), xyz(zero), -1);
    const level = Math.abs(right[0]) > 1 - 1e-9, upright = Math.abs(right[1]) > 1 - 1e-9;
    const flipped = right[0] * up[1] - right[1] * up[0] < 0;
    const where = new Map(f.points.map((p) => [p.id, p.at])), points = new Map(), curves = new Map(), lines = new Map();
    const { sketchLines, sketchCircles, sketchArcs, sketchEllipses, sketchEllipticalArcs, sketchFittedSplines, sketchControlPointSplines } = sketch.sketchCurves;
    const pick = (id) => points.get(id) ?? at(where.get(id));
    // A curve ends in the point it was given, or in one of its own that then has to become that one.
    const keep = (id, end) => {
      const known = points.get(id);
      if (known === undefined) points.set(id, end);
      else if (!known.equals(end)) known.merge(end);
    };
    // On a face that turned, the origin is not where a new sketch has it.
    const home = far(xyz(zero), xyz(sketch.originPoint.geometry)) < 1e-6;
    if (home) points.set("p0", sketch.originPoint);
    else keep("p0", sketch.sketchPoints.add(zero));
    const flat = (p) => [p.geometry.x, p.geometry.y];
    const closer = (id, a, b) => far(flat(a), xyz(at(where.get(id))).slice(0, 2)) <= far(flat(b), xyz(at(where.get(id))).slice(0, 2));

    // A way in the sketch, and the second axis of an ellipse.
    const toward = ([u, v]) => vector(...add(right.map((n) => n * u), up, v)), across = ({ major: [u, v], minor }) => [-v, u].map((n) => n * minor / Math.hypot(u, v));
    const ended = (id, line, start, end) => {
      const [a, b] = [line.startSketchPoint, line.endSketchPoint], [s, e] = closer(start, a, b) ? [a, b] : [b, a];
      keep(start, s); keep(end, e);
      if (id !== undefined) { lines.set(id, line); curves.set(id, line); }
    };
    // Which line of the document each of those is that come by themselves.
    const handles = (f.constraints ?? []).filter((k) => k.rule === "handle"), brought = new Map(), own = new Set(handles.map((k) => k.on[1]));
    for (const c of f.curves) {
      brought.set(c.id, comesWith(c).map((ends) => {
        const those = f.curves.filter((l) => l.shape === "line" && ends.includes(l.start) && ends.includes(l.end));
        const line = those.find((l) => l.construction) ?? those[0];
        if (line) own.add(line.id);
        return [line, ...ends];
      }));
    }

    // The points of a curve without such lines that no sketch shows.
    const bare = (c) => c.shape === "controlspline" && (c.fixed || c.projected);
    const hidden = (c) => (c.shape === "ellipse" && (c.projected || (c.fixed && brought.get(c.id).every(([line]) => !line))) ? c.ends
      : bare(c) ? c.points.slice(1, -1) : []);

    // Fusion gives nothing back for a projection while it puts off computing the sketch.
    const projected = new Map(), faces = [], known = new Map();
    for (const c of f.curves.filter((c) => c.face)) {
      const key = JSON.stringify(c.face), face = known.get(key) ?? faceAt(c.face);
      known.set(key, face);
      (faces.find((one) => one.face.equals(face)) ?? faces[faces.push({ face, all: [] }) - 1]).all.push(c);
    }
    const KINDS = { line: "SketchLine", arc: "SketchArc", circle: "SketchCircle", ellipse: "SketchEllipse", ellipsearc: "SketchEllipticalArc", controlspline: "SketchFixedSpline" };
    // How far a curve there is from being this one. Arcs turn left, seen from one side, and the others can run either way.
    const misses = (c, made) => {
      if (made.objectType.split("::").pop() !== KINDS[c.shape]) return Infinity;
      const beside = (id, p) => far(xyz(at(where.get(id))).slice(0, 2), [p.x, p.y]), off = (id, p) => beside(id, p.geometry);
      if (c.shape === "controlspline") {
        const there = [...made.geometry.controlPoints], all = (ids) => (ids.length === there.length ? Math.max(...ids.map((id, i) => beside(id, there[i]))) : Infinity);
        return Math.min(all(c.points), all([...c.points].reverse()));
      }
      const ends = (p, q) => off(c.start, p) + off(c.end, q);
      const middle = c.shape === "line" ? 0 : off(c.centre, made.centerSketchPoint);
      if (c.shape === "circle") return middle + Math.abs(c.radius - made.radius);
      if (c.shape === "ellipse") return middle + Math.abs(Math.hypot(...c.major) - made.majorAxisRadius) + Math.abs(Math.abs(c.minor) - made.minorAxisRadius);
      const { startSketchPoint: a, endSketchPoint: b } = made;
      return middle + (c.shape === "arc" ? (flipped ? ends(b, a) : ends(a, b)) : Math.min(ends(a, b), ends(b, a)));
    };
    let alone = 0;
    for (const { face, all } of faces) {
      // Brought by the face, lines run round it, and turn when it looks the other way. It brings all it has, once for
      // each time it was projected, and what is not in the document goes again.
      const times = [];
      for (const c of all) {
        const same = JSON.stringify(c.projected), batch = times.find((some) => !some.has(same)) ?? times[times.push(new Map()) - 1];
        batch.set(same, c);
      }
      for (const batch of times) {
        // Of the two halves of an ellipse nothing here tells which is which.
        const wanted = [...batch.values()], pairs = wanted.filter((c) => c.shape === "ellipsearc").map((c) => [c.start, c.end].sort().join());
        if (new Set(pairs).size !== pairs.length) { alone += wanted.length; continue; }
        const made = sketch.project(face).toArray();
        for (const c of wanted) {
          const [miss, i] = made.map((m, i) => [misses(c, m), i]).sort((a, b) => a[0] - b[0])[0] ?? [Infinity];
          if (miss < 1e-3) projected.set(c.id, made.splice(i, 1)[0]);
          else alone += 1;
        }
        for (const m of made) if (!m.deleteMe()) notes.push(`${f.name}: a curve more is there, as it comes with a face and could not be deleted`);
      }
    }
    if (alone > 0) notes.push(`${f.name}: ${alone} of the curves that come with a face could only be projected from their edges there, and will not turn round when it looks the other way`);
    for (const c of f.curves) if (c.projected && !projected.has(c.id)) projected.set(c.id, sketch.project(edgeAt(c.projected)).item(0));
    sketch.isComputeDeferred = true;
    // The ends of splines that hold by themselves: Fusion lets nobody fix those.
    const tied = new Set();
    for (const c of f.curves.filter((c) => !own.has(c.id))) {
      let made;
      if (c.projected) made = projected.get(c.id);
      else if (c.shape === "line") made = sketchLines.addByTwoPoints(pick(c.start), pick(c.end));
      else if (c.shape === "circle") {
        made = sketchCircles.addByCenterRadius(pick(c.centre), c.radius);
        if (c.turned && !flipped) {
          const over = C.Matrix3D.create();
          over.setToRotation(Math.PI, vector(1, 0, 0), at(where.get(c.centre)));
          sketch.move(collection([made]), over);
        }
      }
      else if (c.shape === "ellipse") {
        const middle = where.get(c.centre);
        made = sketchEllipses.add(pick(c.centre), at(add(middle, c.major)), at(add(middle, across(c))));
      } else if (c.shape === "ellipsearc") {
        made = sketchEllipticalArcs.addByEndPoints(pick(c.centre), toward(c.major), toward(across(c)), pick(c.start), pick(c.end));
      } else if (c.shape === "spline") made = sketchFittedSplines.add(collection(c.points.map(pick)));
      else if (c.shape === "controlspline" && c.fixed) {
        const n = c.points.length, bezier = [...Array(n).fill(0), ...Array(n).fill(1)];
        made = sketch.sketchCurves.sketchFixedSplines.addByNurbsCurve(C.NurbsCurve3D.createNonRational(c.points.map((p) => at(where.get(p))), c.degree, bezier, false));
        // One that closes by itself has no ends in Fusion: its point is drawn below, and fixed by itself.
        if (c.points[0] !== c.points[n - 1]) {
          ended(undefined, made, c.points[0], c.points[n - 1]);
          tied.add(c.points[0]).add(c.points[n - 1]);
        }
      } else if (c.shape === "controlspline") made = sketchControlPointSplines.add(c.points.map(pick), c.degree);
      else if (c.turned && !flipped) made = sketchArcs.addByCenterStartEnd(pick(c.centre), pick(c.end), pick(c.start), vector(0, 0, -1));
      else {
        const [from, to] = flipped ? [c.end, c.start] : [c.start, c.end], turn = (id) => {
          const [a, b] = [xyz(at(where.get(id))), xyz(at(where.get(c.centre)))];
          return Math.atan2(a[1] - b[1], a[0] - b[0]);
        };
        const sweep = (((turn(to) - turn(from)) % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
        made = sketchArcs.addByCenterStartSweep(pick(c.centre), pick(from), sweep);
      }
      if (c.centre !== undefined) keep(c.centre, made.centerSketchPoint);
      if (c.start !== undefined) ended(undefined, made, c.start, c.end);
      if (c.projected && bare(c)) ended(undefined, made, c.points[0], c.points.at(-1));
      if (c.shape === "line") lines.set(c.id, made);
      if (c.points && !bare(c)) {
        const through = c.shape === "spline" ? made.fitPoints.toArray() : [...made.controlPoints];
        c.points.forEach((id, i) => keep(id, through[i]));
      }
      const guides = hidden(c).length > 0 ? [] : c.shape === "ellipse" ? [made.majorAxisLine, made.minorAxisLine] : c.shape === "controlspline" ? [...made.controlFrameLines] : [];
      guides.forEach((line, i) => {
        const [drawn, start, end] = brought.get(c.id)[i];
        ended(drawn?.id, line, start, end);
        if (drawn && !drawn.construction) line.isConstruction = false;
      });
      if (c.construction) made.isConstruction = true;
      curves.set(c.id, made);
    }
    const pulled = new Set(handles.flatMap((k) => { const l = f.curves.find((c) => c.id === k.on[1]); return [l.start, l.end]; }));
    const unseen = new Set(f.curves.flatMap(hidden)), shown = f.points.filter((p) => !unseen.has(p.id));
    const held = f.curves.filter((c) => c.fixed), round = held.filter((c) => c.shape !== "controlspline");
    const theirs = new Set(held.flatMap((c) => [c.centre, c.start, c.end, ...(c.ends ?? c.points ?? [])]));
    for (const p of shown) {
      if (pulled.has(p.id) && !points.has(p.id)) continue; // comes with its handle
      if (!points.has(p.id)) points.set(p.id, sketch.sketchPoints.add(at(p.at)));
      if (p.fixed && !(home && p.id === "p0") && !theirs.has(p.id)) points.get(p.id).isFixed = true;
    }
    sketch.isComputeDeferred = false;
    if (held.length > 0) {
      for (const c of round.filter((c) => c.shape === "ellipse" && hidden(c).length > 0)) {
        const made = curves.get(c.id);
        made.minorAxisLine.deleteMe(); made.majorAxisLine.deleteMe();
      }
      sketch.isComputeDeferred = true;
      for (const c of round) curves.get(c.id).isFixed = true;
      for (const p of shown) if (theirs.has(p.id) && !tied.has(p.id) && !(home && p.id === "p0")) points.get(p.id).isFixed = true;
      sketch.isComputeDeferred = false;
    }
    for (const c of f.curves) if (c.closed) curves.get(c.id).isClosed = true;
    for (const { on: [point, line, spline] } of handles) {
      const { points: through } = f.curves.find((c) => c.id === spline), made = curves.get(spline);
      const handle = made.activateTangentHandle(made.fitPoints.item(through.indexOf(point))), { start, end } = f.curves.find((c) => c.id === line);
      // It comes as long as the curve wants it. The other end goes round with the one that is moved.
      const [a, b] = [flat(handle.endSketchPoint), xyz(at(where.get(end)))];
      handle.endSketchPoint.move(vector(b[0] - a[0], b[1] - a[1], 0));
      ended(line, handle, start, end);
      for (const id of [start, end]) if (f.points.find((p) => p.id === id).fixed) points.get(id).isFixed = true;
    }

    const entity = (id) => curves.get(id) ?? points.get(id), rules = sketch.geometricConstraints;
    // A spline has to run as it will before anything is held to it.
    const bends = ({ rule, on }) => rule === "tangent" && f.curves.some((c) => c.shape === "spline" && on.includes(c.id));
    const all = f.constraints ?? [], ordered = [...all.filter(bends), ...all.filter((k) => !bends(k))];
    let tilted = 0;
    for (const { rule, on } of ordered) {
      if (rule === "handle") continue;
      try {
        if (rule === "polygon") {
          const round = f.curves.filter((c) => c.shape === "line" && on.includes(c.start) && on.includes(c.end));
          rules.addPolygon(round.map((c) => curves.get(c.id)));
          continue;
        }
        let name = RULES[rule];
        if (TURNED[name] !== undefined && !level) {
          if (!upright) { tilted += 1; continue; }
          name = TURNED[name];
        }
        rules[`add${name}`](...on.map(entity));
      } catch (e) {
        notes.push(`${f.name}: a ${rule} constraint was left out (${e.message})`);
      }
    }
    const dimensions = sketch.sketchDimensions, D = F.DimensionOrientations, placed = [];
    for (const { value: q, measure, on, text } of f.dimensions ?? []) {
      const [one, two] = on.map(entity), words = at(text), aligned = measure === "distancex" || measure === "distancey";
      if (aligned && !level && !upright) { tilted += 1; continue; }
      const across = (measure === "distancex") === level;
      const measured = () => {
        if (measure === "distance") return dimensions.addDistanceDimension(one, two, D.AlignedDimensionOrientation, words);
        if (aligned) return dimensions.addDistanceDimension(one, two, across ? D.HorizontalDimensionOrientation : D.VerticalDimensionOrientation, words);
        if (measure === "offset") return dimensions.addOffsetDimension(one, two, words);
        if (measure === "radius") return dimensions.addRadialDimension(one, words);
        if (measure === "diameter") return dimensions.addDiameterDimension(one, words);
        if (measure === "majorradius") return dimensions.addEllipseMajorRadiusDimension(one, words);
        if (measure === "minorradius") return dimensions.addEllipseMinorRadiusDimension(one, words);
        return dimensions.addAngularDimension(one, two, corner(one, two, q.value));
      };
      placed.push({ q, measured, made: measured(), below: q.value < 0 });
    }
    // The side a dimension is drawn on is Fusion's positive one. For a value below zero that has to be
    // the other side: go there first, and measure again. All of them, or they would change order.
    const below = placed.filter((d) => d.below);
    for (const { made, q } of below) made.parameter.value = q.value;
    if (below.length > 0) {
      for (const { made } of placed) made.deleteMe();
      for (const d of placed) d.made = d.measured();
    }
    for (const { made, q } of placed) christen(made.parameter, q, false);
    if (tilted > 0) {
      notes.push(`${f.name}: ${tilted} horizontal or vertical constraints and dimensions were left out, because the axes of a new sketch there slant to those it has here.`);
    }
    // A tangent pulls as hard as the curve ran when it was made, and the points may have moved since.
    for (const c of f.curves.filter((c) => c.control)) {
      const there = [...curves.get(c.id).geometry.controlPoints], off = Math.max(...c.control.map((p, i) => far(xyz(there[i]), xyz(at(p)))));
      if (off > 1e-6) notes.push(`${f.name}: a spline runs up to ${(off * 10).toPrecision(2)} mm otherwise there, because its tangents pull as if they were made now`);
    }
    const off = Math.max(...shown.map((p) => far(flat(points.get(p.id)), xyz(at(p.at)).slice(0, 2))));
    if (off > 1e-6) notes.push(`${f.name}: a point is ${(off * 10).toPrecision(2)} mm from where Mahito has it`);
    sketches.set(f.id, { sketch, lines, points, curves });
    return sketch;
  }

  // Where the text of an angle has to be for the angle to be the one meant: between those two of
  // the four arms that are that far apart. 200 and -160 degrees are 160 apart, on some side.
  function corner(one, two, value) {
    const angle = Math.acos(Math.cos(value));
    const [a, b, c, d] = [one.startSketchPoint, one.endSketchPoint, two.startSketchPoint, two.endSketchPoint].map((p) => [p.geometry.x, p.geometry.y]);
    const u = unit(add(b, a, -1)), v = unit(add(d, c, -1)), across = u[0] * v[1] - u[1] * v[0], gap = add(c, a, -1);
    const meet = add(a, u, (gap[0] * v[1] - gap[1] * v[0]) / across);
    const ways = [[u, v], [u, v.map((n) => -n)]].map(([p, q]) => [Math.abs(Math.acos(Math.max(-1, Math.min(1, dot(p, q)))) - angle), p, q]);
    const [, p, q] = ways.sort((m, n) => m[0] - n[0])[0], middle = unit(add(p, q));
    const reach = Math.max(0.5, ...[a, b, c, d].map((e) => far(e, meet) / 2));
    return point(...add(meet, middle, reach), 0);
  }

  // --- features ----------------------------------------------------------------------------------

  const feature = (component, kind, args, fill) => {
    const list = component.features[`${kind}Features`], input = list.createInput(...args);
    fill(input);
    return list.add(input);
  };
  const distance = (q) => F.DistanceExtentDefinition.create(amount(q));
  const inPieces = "it has a side face in pieces here, as Mahito made them up to 0.1.4, and Fusion makes one face of those";
  // What a feature does, and the bodies it keeps to. Without a list, as in an older document, Fusion chooses
  // them. It does for an empty one as well, so a join that has none but touches something is a new body there.
  const doing = (f) => {
    const kept = (f.bodies ?? []).filter((b) => !b.away), away = (f.bodies ?? []).filter((b) => b.away);
    const apart = f.operation === "join" && f.alone;
    if (away.length > 0) notes.push(`${f.name}: it keeps to ${away.map((b) => b.name).join(", ")}, which Fusion was not told, as it is not there now`);
    if (f.in_pieces) notes.push(`${f.name}: ${inPieces}. Made anew it has one here too`);
    if (apart) notes.push(`${f.name}: it is joined to nothing, also where it touches something, so it is a new body there and not a join`);
    const all = kept.length > 0 ? standing(f.component) : [];
    return { operation: operation(apart ? "new" : f.operation ?? "cut"), bodies: all.length === kept.length ? all : kept.map(bodyAt) };
  };
  const threadOf = (t, inside) => F.ThreadInfo.create(false, inside, t.of, t.designation, t.class, !t.left);
  const reaching = (made, { reach }) => {
    if (reach) { christen(made.threadOffset, reach.offset); christen(made.threadLength, reach.length); }
  };

  const sheet = sheets({ outline, components, sketches, done, amount, ready, later, christen, profileAt, edgeAt, faceAt, firstOf, forward });

  const MAKE = {
    sketch: draw,
    sheet: sheet.make,
    plane(component, f) {
      const input = component.constructionPlanes.createInput();
      input.setByOffset(planeOf(component, f.from), amount(f.offset));
      const made = component.constructionPlanes.add(input);
      christen(made.definition.offset, f.offset);
      return made;
    },
    datum(component, f) {
      const [[how, of]] = Object.entries(f.by), word = f.makes;
      const plane = (r) => planeOf(component, r), line = (r) => axisOf(component, r), spot = (r) => pointOf(component, r);
      const [method, ...from] = {
        through: () => ["OffsetThroughPoint", plane(of.plane), spot(of.point)],
        angle: () => ["Angle", line(of.line), amount(of.angle), plane(of.plane)],
        // Any plane will do that is not square to the axis.
        about: () => { const wall = faceAt(of.face), { x, y, z } = wall.geometry.axis; return ["AngleOnCurvedFace", wall, amount(of.angle), plane({ origin: Math.abs(y) < 0.9 * Math.hypot(x, y, z) ? "XZ" : "XY" })]; },
        middle: () => ["TwoPlanes", plane(of.one), plane(of.two)],
        tangent: () => ["Tangent", faceAt(of.face), amount(of.angle), plane(of.plane)],
        touching: () => ["TangentAtPoint", faceAt(of.face), spot(of.point)],
        points: () => ["ThreePoints", spot(of.one), spot(of.two), spot(of.three)],
        lines: () => ["TwoEdges", line(of.one), line(of.two)],
        across: () => ["DistanceOnPath", curveOf(of.curve), amount(of.at)],
        round: () => ["CircularFace", faceAt(of.face)],
        along: () => ["Edge", line(of.line)],
        between: () => ["TwoPoints", spot(of.one), spot(of.two)],
        crossing: () => ["TwoPlanes", plane(of.one), plane(of.two)],
        normal: () => [of.bare ? "PerpendicularAtPoint" : "NormalToFaceAtPoint", faceAt(of.face), spot(of.point)],
        at: () => ["Point", spot(of.point)],
        centre: () => ["Center", curveOf(of.curve)],
        meeting: () => ["TwoEdges", line(of.one), line(of.two)],
        piercing: () => ["EdgePlane", line(of.line), plane(of.plane)],
        corner: () => ["ThreePlanes", plane(of.one), plane(of.two), plane(of.three)],
        part: () => ["DistanceOnPath", curveOf(of.curve), amount(of.at)],
      }[how]();
      const list = component[{ Plane: "constructionPlanes", Axis: "constructionAxes", Point: "constructionPoints" }[word]], input = list.createInput();
      input[`setBy${method}`](...from);
      const made = list.add(input);
      if (of.angle) christen(made.definition.angle, of.angle);
      if (of.at) {
        const parameter = component.modelParameters.toArray().find((p) => p.createdBy !== null && p.createdBy.equals(made));
        if (parameter === undefined) notes.push(`${f.name}: how far along the curve it is has no parameter there`);
        else christen(parameter, of.at);
      }
      return made;
    },
    extrude(component, f) {
      const { distance: one, symmetric, sides, all } = f.extent, { operation, bodies } = doing(f);
      const make = () => feature(component, "extrude", [profiles(f), operation], (input) => {
        if (one) {
          input.setDistanceExtent(false, amount(one.distance));
          if (one.taper.value !== 0) input.taperAngle = amount(one.taper);
        } else if (symmetric) input.setSymmetricExtent(amount(symmetric.distance), symmetric.full, amount(symmetric.taper));
        else if (sides) input.setTwoSidesExtent(distance(sides.one.distance), distance(sides.two.distance), amount(sides.one.taper), amount(sides.two.taper));
        else if (all.direction === "both") input.setTwoSidesExtent(F.ThroughAllExtentDefinition.create(), F.ThroughAllExtentDefinition.create());
        else input.setAllExtent(F.ExtentDirections[all.direction === "positive" ? "PositiveExtentDirection" : "NegativeExtentDirection"]);
        if (bodies.length > 0) input.participantBodies = bodies;
      });
      // Without a list Fusion takes what is in the way, which at the origin may be something else.
      const made = all && bodies.length > 0 ? atOrigin(f.component, make) : make();
      if (one) { christen(made.extentOne.distance, one.distance); christen(made.taperAngleOne, one.taper, one.taper.value !== 0); }
      if (symmetric) { christen(made.symmetricExtent.distance, symmetric.distance); christen(made.symmetricExtent.taperAngle, symmetric.taper); }
      if (sides) {
        christen(made.extentOne.distance, sides.one.distance); christen(made.taperAngleOne, sides.one.taper);
        christen(made.extentTwo.distance, sides.two.distance); christen(made.taperAngleTwo, sides.two.taper);
      }
      return made;
    },
    revolve(component, f) {
      const { operation, bodies } = doing({ ...f, bodies: f.bodies ?? f.meets });
      const made = feature(component, "revolve", [profiles(f), axisOf(component, f.axis), operation], (input) => {
        input.setAngleExtent(f.symmetric, amount(f.angle));
        if (bodies.length > 0) input.participantBodies = bodies;
      });
      christen(made.extentDefinition.angle, f.angle);
      return made;
    },
    sweep(component, f) {
      const path = pathOf(component, f.path), { operation, bodies } = doing(f);
      const made = feature(component, "sweep", [profiles(f), path, operation], (input) => {
        if (f.one.value !== 1) input.distanceOne = amount(f.one);
        if (f.two && f.two.value !== 1) input.distanceTwo = amount(f.two);
        if (f.parallel) input.orientation = F.SweepOrientationTypes.ParallelOrientationType;
        if (bodies.length > 0) input.participantBodies = bodies;
      });
      // How far it goes can only be asked for from before it.
      made.timelineObject.rollTo(true);
      const { distanceOne: one, distanceTwo: two, twistAngle: twist, taperAngle: taper } = made;
      forward();
      christen(one ?? two, f.one, f.one.value !== 1);
      if (f.two && one && two) christen(two, f.two, f.two.value !== 1);
      christen(twist, f.twist, f.twist.value !== 0);
      christen(taper, f.taper, f.taper.value !== 0);
      return made;
    },
    loft(component, f) {
      const { operation, bodies } = doing(f), held = f.sections.map(({ end }, i) => [end, i]).filter(([end]) => end);
      const made = feature(component, "loft", [operation], (input) => {
        const sections = f.sections.map(({ through: { face, point: p, ...some } }) => input.loftSections.add(
          face ? inFirst(f.component, faceAt(face)) : p ? inFirst(f.component, sketches.get(p[0]).points.get(p[1])) : profiles({ ...some, component: f.component })));
        for (const [end, i] of held) {
          if (end.kind === "direction") sections[i].setDirectionEndCondition(amount(end.angle), amount(end.weight));
          else sections[i].setPointTangentEndCondition(amount(end.weight));
        }
        if (f.closed) input.isClosed = true;
        if (bodies.length > 0) input.participantBodies = bodies;
      });
      if (held.length > 0) {
        // Its sections can only be asked for from before it.
        made.timelineObject.rollTo(true);
        const set = held.map(([end, i]) => { const it = made.loftSections.item(i).endCondition; return [end, end.angle && it.angle, it.weight]; });
        design.timeline.moveToEnd();
        for (const [end, angle, weight] of set) { if (end.angle) christen(angle, end.angle); christen(weight, end.weight); }
      }
      return made;
    },
    hole(component, f) {
      const list = component.features.holeFeatures, { counterbore: bore, countersink: sink } = f.head ?? {};
      const input = bore ? list.createCounterboreInput(amount(f.diameter), amount(bore.diameter), amount(bore.depth))
        : sink ? list.createCountersinkInput(amount(f.diameter), amount(sink.diameter), amount(sink.angle)) : list.createSimpleInput(amount(f.diameter));
      input.tipAngle = amount(f.tip);
      const { edges, edge, point: free, centre } = f.by ?? {}, seen = (ref) => inFirst(f.component, edgeAt(ref));
      if (f.by === undefined) {
        const points = f.points.map((id) => inFirst(f.component, sketches.get(f.sketch).points.get(id)));
        if (points.length === 1) input.setPositionBySketchPoint(points[0]); else input.setPositionBySketchPoints(collection(points));
      } else {
        const on = inFirst(f.component, planeOf(component, f.on));
        if (free) input.setPositionByPoint(on, point(...free.at));
        if (edges) input.setPositionByPlaneAndOffsets(on, point(...edges.hint.at), ...[edges.one, edges.two].filter(Boolean).flatMap((by) => [seen(by.edge), amount(by.distance)]));
        if (centre) input.setPositionAtCenter(on, seen(centre));
        if (edge) {
          const own = edgeAt(edge.edge), parts = ["start", "middle", "end"];
          if (otherwise(own, edge.edge)) parts.reverse();
          input.setPositionOnEdge(on, inFirst(f.component, own), parts.indexOf(edge.part));
        }
      }
      if (f.turned) input.isDefaultDirection = false;
      if (f.to) input.setOneSideToExtent(inFirst(f.component, planeOf(component, f.to)), false);
      else if (f.depth) input.setDistanceExtent(amount(f.depth)); else input.setAllExtent(F.ExtentDirections.PositiveExtentDirection);
      const { bodies } = doing(f);
      if (bodies.length > 0) input.participantBodies = bodies;
      if (f.thread) {
        input.setToTappedHole(threadOf(f.thread, true));
        if (f.thread.reach) input.setLengthAndOffset(amount(f.thread.reach.length), amount(f.thread.reach.offset));
        else input.isFullLength = true;
      }
      const made = list.add(input);
      if (f.depth) christen(made.extentDefinition.distance, f.depth);
      christen(made.holeDiameter, f.diameter); christen(made.tipAngle, f.tip);
      if (bore) { christen(made.counterboreDepth, bore.depth); christen(made.counterboreDiameter, bore.diameter); }
      if (sink) { christen(made.countersinkAngle, sink.angle); christen(made.countersinkDiameter, sink.diameter); }
      if (edges) christen(made.holePositionDefinition.offsetOne, edges.one.distance);
      if (edges?.two) christen(made.holePositionDefinition.offsetTwo, edges.two.distance);
      if (f.thread) reaching(made.thread, f.thread);
      return made;
    },
    thread(component, f) {
      const faces = f.faces.map(faceAt), { reach } = f.thread;
      const made = feature(component, "thread", [collection(faces), threadOf(f.thread, f.inside)], (input) => {
        if (f.thread.left) input.isRightHanded = false; // what the info says does not count here
        if (!reach) return;
        // A face may run the other way here, and then its high end is the other one.
        const turned = faces.map((face, i) => dot(highEnd(face), f.axes[i]) < 0);
        if (turned.some((t) => t !== turned[0])) notes.push(`${f.name}: the thread starts at the other end on some of its faces`);
        input.isFullLength = false;
        input.threadOffset = amount(reach.offset);
        input.threadLength = amount(reach.length);
        input.threadLocation = F.ThreadLocations[(f.end === "low") !== turned[0] ? "LowEndThreadLocation" : "HighEndThreadLocation"];
      });
      reaching(made, f.thread);
      return made;
    },
    fillet(component, f) {
      const list = component.features.filletFeatures, input = list.createInput();
      for (const set of f.sets) input.edgeSetInputs.addConstantRadiusEdgeSet(collection(set.edges.map(edgeAt)), amount(set.size), set.chain);
      const made = list.add(input);
      f.sets.forEach((set, i) => christen(made.edgeSets.item(i).radius, set.size));
      return made;
    },
    chamfer(component, f) {
      const list = component.features.chamferFeatures, input = list.createInput2(), sets = input.chamferEdgeSets;
      for (const { edges, size: one, second, chain } of f.sets) {
        const on = collection(edges.map(edgeAt));
        if (second) sets.addTwoDistancesChamferEdgeSet(on, amount(one), amount(second), false, chain);
        else sets.addEqualDistanceChamferEdgeSet(on, amount(one), chain);
      }
      const made = list.add(input);
      f.sets.forEach(({ size: one, second }, i) => {
        const set = made.edgeSets.item(i);
        christen(second ? set.distanceOne : set.distance, one);
        if (second) christen(set.distanceTwo, second);
      });
      return made;
    },
    shell(component, f) {
      const what = collection([...f.faces.map(faceAt), ...(f.bodies ?? []).map(bodyAt)]);
      const made = feature(component, "shell", [what, true], (input) => { input.insideThickness = amount(f.thickness); });
      christen(made.insideThickness, f.thickness);
      return made;
    },
    whole(component, f) {
      const first = firstOf(f.component), at = f.component === "root";
      // What says how a body moves has to be told as it is seen in an occurrence of its component.
      const seen = (it) => (mahito || first === null ? it : it.createForAssemblyContext(first));
      const spot = (ref) => seen(pointOf(component, ref)), bodies = () => collection(f.bodies.map(bodyAt));
      const tool = ({ plane, curve, round }) => (plane ? planeOf(component, plane) : round ? faceAt(round) : curveOf({ curve }));
      const move = (set, names = {}) => {
        const made = (() => {
          const list = component.features.moveFeatures, input = list.createInput2(bodies());
          set(input);
          return list.add(input);
        })();
        for (const [name, q] of Object.entries(names)) christen(made.definition[name], q);
        return made;
      };
      const line = (ref, q, what, units) => {
        const own = axisOf(component, ref), turned = ref.edge && otherwise(own, ref.edge);
        return [seen(own), turned ? reversed(`${f.name}: the edge it goes by runs the other way in Fusion, so its ${what} is turned round there`, q, units) : q];
      };
      const steps = ({ x, y, z }) => ({ xDistance: x, yDistance: y, zDistance: z });
      const MOVES = {
        free(matrix) {
          const own = C.Matrix3D.create(), stance = stands(f.component);
          own.setWithArray(matrix);
          return move((input) => input.defineAsFreeMove(product(stance, own, inverse(stance))));
        },
        steps: (by) => move((input) => input.defineAsTranslateXYZ(...[by.x, by.y, by.z].map(amount), at), steps(by)),
        along(by) {
          const [axis, distance] = line(by.line, by.distance, "distance", outline.units);
          return move((input) => input.defineAsTranslateAlongEntity(axis, amount(distance)), { distance });
        },
        turn(by) {
          const [axis, angle] = line(by.axis, by.angle, "angle", "deg");
          return move((input) => input.defineAsRotate(axis, amount(angle)), { angle });
        },
        onto: (by) => move((input) => input.defineAsPointToPoint(spot(by.from), spot(by.to))),
        place: (by) => move((input) => input.defineAsPointToPosition(spot(by.point), ...[by.x, by.y, by.z].map(amount), at), steps(by)),
      };
      return {
        move() { const [[how, by]] = Object.entries(f.by); return MOVES[how](by); },
        copy: () => component.features.copyPasteBodies.add(bodies()),
        remove: () => component.features.removeFeatures.add(bodyAt(f.body)),
        split: () => feature(component, "splitBody", [bodies(), tool(f.by), true], () => {}),
        divide: () => feature(component, "splitFace", [collection(f.faces.map(faceAt)), tool(f.by), true], () => {}),
        scale() {
          const made = feature(component, "scale", [bodies(), pointOf(component, f.about), C.ValueInput.createByReal(f.factor.value)], () => {});
          // Fusion rounds the factor a scale is made with, but not the one it is given then.
          christen(made.scaleFactor, f.factor, false);
          return made;
        },
      }[f.does]();
    },
    combine: (component, f) => feature(component, "combine", [bodyAt(f.target), collection(f.tools.map(bodyAt))], (input) => {
      input.operation = operation(f.operation);
      input.isKeepToolBodies = f.keep;
    }),
    mirror: (component, f) => feature(component, "mirror", [repeated(f.what), planeOf(component, f.plane)], (input) => { if (f.combine) input.isCombine = true; }),
    rectangular(component, f) {
      const spacing = F.PatternDistanceType[f.whole ? "ExtentPatternDistanceType" : "SpacingPatternDistanceType"];
      const rows = [f.one, f.two].filter(Boolean), axes = rows.map((row) => axisOf(component, row.axis));
      const against = rows.map(({ course }, i) => {
        const { edge } = rows[i].axis, runs = course.runs ? heading(axes[i]) : undefined;
        if (edge && !straight(axes[i])) return otherwise(axes[i], edge);
        return runs ? dot(runs, course.goes) < 0 : course.against;
      });
      const [one, two] = rows.map((row, i) => (against[i] ? reversed(`${f.name}: along the same line or edge Fusion goes the other way, so its distance in direction ${["one", "two"][i]} is turned round there`, row.distance, outline.units) : row.distance));
      if (against.includes(null)) notes.push(`${f.name}: Mahito does not know which way Fusion goes along its edge, so its copies can be on the other side there. Look where they are.`);
      if (rows.some(({ course }) => course.unseen)) notes.push(`${f.name}: what it goes along is not there while it is suppressed, so nobody looked which way Fusion goes. Once it is not, look where its copies are.`);
      const args = [repeated(f.what), axes[0], amount(f.one.count), amount(one), spacing];
      const made = feature(component, "rectangularPattern", args, (input) => {
        if (f.two) input.setDirectionTwo(axes[1], amount(f.two.count), amount(two));
        // Left to itself, Fusion makes three rows of one, on top of each other.
        else if ("quantityTwo" in input) input.quantityTwo = C.ValueInput.createByReal(1);
        if (f.one.symmetric) input.isSymmetricInDirectionOne = true;
        if (f.two?.symmetric) input.isSymmetricInDirectionTwo = true;
      });
      if (f.without) {
        const [n, m] = [f.one, f.two].map((row) => many(row?.count)), before = (row, count) => (row?.symmetric ? Math.floor((count - 1) / 2) : 0);
        leaveOut(made, f, f.without.map(([i, j]) => [i + before(f.one, n), j + before(f.two, m)]), n, m);
      }
      christen(made.quantityOne, f.one.count); christen(made.distanceOne, one);
      if (f.two) { christen(made.quantityTwo, f.two.count); christen(made.distanceTwo, two); }
      return made;
    },
    along(component, f) {
      // It makes none of fewer than two, but one can become that.
      const few = f.count.value < 1.5, count = few ? C.ValueInput.createByReal(2) : amount(f.count);
      const args = [repeated(f.what), pathOf(component, f.path), count, amount(f.distance), F.PatternDistanceType[f.whole ? "ExtentPatternDistanceType" : "SpacingPatternDistanceType"]];
      const made = feature(component, "pathPattern", args, (input) => {
        if (f.symmetric) input.isSymmetric = true;
        if (f.turned) input.isOrientationAlongPath = true;
      });
      // Given when it is made, Fusion rounds the distance and forgets how it was said.
      christen(made.quantity, f.count, !few); christen(made.distance, f.distance, false);
      return made;
    },
    circular(component, f) {
      // All the way round it comes to the same.
      const axis = axisOf(component, f.axis), part = Math.abs(f.angle.value) < 2 * Math.PI - 1e-9;
      const against = f.axis.edge ? otherwise(axis, f.axis.edge) : f.course?.against;
      const angle = part && against ? reversed(`${f.name}: about the same face or edge Fusion turns the other way, so its angle is turned round there`, f.angle, "deg") : f.angle;
      if (part && against === null) notes.push(`${f.name}: Mahito does not know which way Fusion turns about its face, so its copies can be on the other side there. Look where they are.`);
      const made = feature(component, "circularPattern", [repeated(f.what), axis], (input) => {
        input.quantity = amount(f.count);
        input.totalAngle = amount(angle);
        input.isSymmetric = f.symmetric;
      });
      const n = many(f.count);
      if (f.without) leaveOut(made, f, f.without.map((i) => [i + (f.symmetric ? Math.floor(n / 2) : 0), 0]), n, 1);
      christen(made.quantity, f.count); christen(made.totalAngle, angle);
      return made;
    },
    occurrence(component, f) {
      const matrix = C.Matrix3D.create(), known = components.get(f.places), start = f.start ?? f.transform;
      matrix.setWithArray(start);
      let given = matrix;
      if (known && f.component !== "root") {
        // In a component Fusion takes a matrix M for W⁻¹·S·W·S⁻¹·M: W is where the component is, and S the first one.
        const W = stands(f.component), S = stands(f.places);
        given = product(S, inverse(W), inverse(S), W, matrix);
      }
      const made = known ? component.occurrences.addExistingComponent(known, given) : component.occurrences[outline.components.find((c) => c.id === f.places).rule ? "addNewSheetMetalComponent" : "addNewComponent"](matrix);
      if (!known) {
        components.set(f.places, made.component);
        call(made.component, outline.components.find((c) => c.id === f.places).name);
        sheet.rule(f.places);
      }
      // To Fusion an identity matrix says nothing, and the copy goes to where the first one is. It can be put elsewhere
      // from just after it, seen from the root, with the timeline rolled back.
      if (known && made.initialTransform.asArray().some((v, i) => Math.abs(v - start[i]) > 1e-9)) {
        const last = component.sketches.add(component.xYConstructionPlane); // there has to be something to roll back
        made.timelineObject.rollTo(false);
        const within = firstOf(f.component), seen = within === null ? made : made.createForAssemblyContext(within);
        seen.initialTransform = product(stands(f.component), matrix);
        design.timeline.moveToEnd();
        last.deleteMe();
        forward();
      }
      if (made.isGroundToParent !== f.grounded) made.isGroundToParent = f.grounded;
      return made;
    },
    joint(component, f) {
      // Fusion adds no joint whose first part is pinned, but takes it well when that is pinned before it afterwards.
      const part = f.one.occurrence ? done.get(f.one.occurrence) : undefined, held = part?.isGrounded;
      if (held) { back(); part.isGrounded = false; }
      const side = ({ occurrence, on }) => {
        const native = on.point ? pointOf(occurrence ? done.get(occurrence).component : component, on.point) : on.face ? faceAt(on.face) : edgeAt(on.edge);
        const seen = occurrence ? native.createForAssemblyContext(done.get(occurrence)) : native, centre = F.JointKeyPointTypes.CenterKeyPoint;
        if (on.point) return [F.JointGeometry.createByPoint(seen), false];
        return on.face ? [F.JointGeometry.createByPlanarFace(seen, null, centre), false] : [F.JointGeometry.createByCurve(seen, centre), otherwise(native, on.edge)];
      };
      // Seen from an edge that runs the other way there, the first part comes the other way round. Seen from one of the
      // second part all that follows does.
      const [[one, first], [two, second]] = [side(f.one), side(f.two)], told = `${f.name}: an edge it is on runs the other way in Fusion, so`;
      const other = (q, what, units) => (second && !isZero(q) ? reversed(`${told} its ${what} is turned round there`, q, units) : q);
      const offset = other(f.offset, "offset", outline.units), angle = other(f.angle, "angle", "deg"), flip = f.flip !== (first !== second);
      if (first !== second) notes.push(`${told} it is ${flip ? "" : "not "}flipped there`);
      const input = component.joints.createInput(one, two), { kind, axis } = f.motion;
      const moves = kind !== "rigid" && axis !== "X", turned = second && moves ? -f.motion.value : f.motion.value;
      if (second && moves && turned) notes.push(`${told} its motion is turned round there`);
      if (second && (isZero(f.offset) || isZero(f.angle) || (moves && !turned))) notes.push(`${told} a motion, an offset or an angle of 0 that is changed there later goes the other way`);
      const along = axis && F.JointDirections[`${axis}AxisJointDirection`];
      input.offset = amount(offset); input.angle = amount(angle); input.isFlipped = flip;
      if (kind === "revolute") input.setAsRevoluteJointMotion(along);
      else if (kind === "slider") input.setAsSliderJointMotion(along);
      else input.setAsRigidJointMotion();
      const made = component.joints.add(input);
      christen(made.offset, offset); christen(made.angle, angle);
      if (held) { made.timelineObject.rollTo(true); part.isGrounded = true; forward(); }
      const drive = () => { made.jointMotion[kind === "revolute" ? "rotationValue" : "slideValue"] = turned; };
      if (turned) drive();
      if (kind === "revolute" && made.healthState === 0 && Math.abs(made.jointMotion.rotationValue - turned) > 1e-7) rounded.push(f.name);
      if (turned && !f.suppressed) driven.push(drive);
      return made;
    },
  };

  // Which copies a pattern leaves out can only be told it from just before it, by their number, row after row.
  const many = (count) => Math.max(1, Math.round(count?.value ?? 1));
  const leaveOut = (made, f, places, n, rows) => {
    const ids = places.filter(([i, j]) => i >= 0 && j >= 0 && i < n && j < rows).map(([i, j]) => i + n * j).sort((a, b) => a - b);
    if (ids.length < f.without.length) notes.push(`${f.name}: it leaves out copies that it does not have now, and those will be there once it has more`);
    if (ids.length === 0) return;
    made.timelineObject.rollTo(true);
    // Fusion does it, and says all the same that it is not implemented.
    try { made.suppressedElementsIds = ids; } catch { /* What came of it is looked at. */ }
    forward();
    const out = list(read(made, "suppressedElementsIds"));
    if (String([...out].sort((a, b) => a - b)) !== String(ids)) throw new Error("the copies it leaves out were not taken");
  };

  // One that is there with that name and density will do, wherever it comes from. Any other is a copy, so
  // that nothing depends on what libraries a person has.
  const dense = (m) => m.materialProperties.itemById("structural_Density")?.value;
  const isOf = (m, { name, density }) => m.name === name && Math.abs(dense(m) - parseFloat(density)) <= 1e-9 * parseFloat(density);
  const wanted = new Map(outline.materials.map((m) => [m.name, m])), found = new Map();
  const material = (name) => {
    if (found.has(name)) return found.get(name);
    const all = design.materials.toArray(), want = wanted.get(name);
    let made = all.find((m) => isOf(m, want));
    if (made === undefined) {
      const free = [name, ...all.map((_, i) => `${name} (${i + 1})`)].find((n) => all.every((m) => m.name !== n));
      if (free !== name) notes.push(`${name}: the material is called ${free} there, because there is another ${name}`);
      made = design.materials.addByCopy(all.find((m) => dense(m) !== undefined), free);
      made.materialProperties.itemById("structural_Density").value = parseFloat(want.density);
      if ("description" in made) made.description = "Mahito: only the name and the density count";
    }
    found.set(name, made);
    return made;
  };
  // A body that a feature joins into another or takes away can only be given its material before that.
  const ending = [];
  const give = (made, name) => { if (!isOf(made.material, wanted.get(name))) made.material = material(name); };
  const leave = (body, f) => {
    try {
      const made = bodyAt(body);
      give(made, body.material);
      ending.push([body, made.name]);
    } catch {
      notes.push(`${body.name}: it goes into ${f.name}, and that it is made of ${body.material} was left out`);
    }
  };

  // Fusion numbers a name that is taken. A document can still hold one twice: Mahito did not always
  // number them, and neither program does with the names it gives new features itself.
  const call = (made, name) => {
    if (made.name !== name) made.name = name;
    if (made.name !== name) notes.push(`${name}: it is called ${made.name} there, because something else has that name already`);
  };
  // A feature gets no name that a sketch, a construction or a joint has, but they get one that a feature has. So
  // those step aside until every feature has its name.
  const yields = (f) => ["sketch", "plane", "datum", "joint"].includes(f.type), waiting = [];
  const taken = new Set(outline.timeline.filter((f) => !yields(f)).map((f) => `${f.component} ${f.name}`));

  const bent = outline.timeline.some((f) => f.type === "sheet");
  for (const f of outline.timeline) {
    try {
      for (const body of f.ends ?? []) leave(body, f);
      const made = MAKE[f.type](components.get(f.component), f);
      done.set(f.id, made);
      if (yields(f) && taken.has(`${f.component} ${f.name}`)) {
        made.name = `Mahito ${waiting.length}`;
        waiting.push([made, f.name]);
      } else if (f.type !== "occurrence") call(made, f.name);
      // A pin counts for the joints after it only, and Fusion does not add one whose first part is pinned.
      for (const it of outline.timeline) for (const pin of it.pins ?? []) if (pin.after === f.id) { back(); done.get(it.id).isGrounded = pin.on; forward(); }
      if (f.suppressed) made.timelineObject.isSuppressed = true;
    } catch (e) {
      blame(e, `${f.name} could not be rebuilt`);
      const older = outline.timeline.filter((p) => p.in_pieces).map((p) => p.name).join(", ");
      throw new Error(`${f.name} could not be rebuilt${bent ? ` in Fusion ${app.version}` : ""}: ${e.message}${older && ` (${older} can be why: ${inPieces})`}`);
    }
  }
  if (bent) design.activateRootComponent();
  for (const c of sheet.unruled()) notes.push(`${c.name}: it goes by a sheet metal rule, which Fusion only gives it with its first flange, so that was left out`);
  for (const [parameter, expression] of later) parameter.expression = expression;
  for (const [made, name] of waiting) call(made, name);
  if (rounded.length > 0) notes.push(`${rounded.join(", ")}: turned a little otherwise there, as Fusion rounds the angle a joint is driven to`);
  const beside = outline.timeline.filter((f) => f.beside).map((f) => f.name);
  if (beside.length > 0) notes.push(`${beside.join(", ")}: in the middle that Fusion gives the face there, and a little beside that here, as Mahito had it up to 0.1.4`);
  const moved = outline.timeline.filter((f) => f.placed).map((f) => f.name);
  if (moved.length > 0) notes.push(`${moved.join(", ")}: put where it is now. Where it was before that was left out, so grounding does not bring it back there`);
  const elsewhere = outline.timeline.filter((f) => f.start && !f.doubt).map((f) => f.name);
  if (elsewhere.length > 0) notes.push(`${elsewhere.join(", ")}: put somewhere else at first, as Fusion moves more of them when their joints are driven. They come to the same place`);
  for (const [doubt, why] of [["loop", "those close a loop"], ["held", "one was driven before the parts on both its sides were held"], ["warning", "one of those has a warning"]]) {
    const parts = outline.timeline.filter((f) => f.doubt === doubt).map((f) => f.name);
    if (parts.length > 0) notes.push(`${parts.join(", ")}: Mahito does not know where Fusion puts them when it drives their joints, as ${why}. Compare their places with those in Mahito`);
  }
  // Two bodies may have each other's name, and Fusion would number the second: all step aside first.
  const arrived = outline.bodies.map((body) => {
    try { return [bodyAt(body), body]; } catch (e) { blame(e, `${body.name} was not found`); throw e; }
  });
  const misnamed = arrived.map(([made, { name }]) => [made, name]).filter(([made, name]) => made.name !== name);
  misnamed.forEach(([made], i) => { made.name = `Mahito ${i}`; });
  for (const [made, name] of misnamed) call(made, name);

  // --- materials -------------------------------------------------------------------------------

  const steel = "Steel";
  for (const name of wanted.keys()) if (name !== steel) material(name); // also those that nothing is made of
  // What a component is given goes to all that is in it, so the outer ones come first and the bodies last.
  const placed = outline.timeline.filter((f) => f.type === "occurrence");
  const depth = (id) => Math.max(0, ...placed.filter((f) => f.places === id).map((f) => 1 + depth(f.component)));
  const otherSteel = !isOf(design.materials.item(0), wanted.get(steel));
  if (outline.components.some((c) => c.material) || otherSteel) {
    const inward = outline.components.filter((c) => components.has(c.id)).map((c) => [depth(c.id), c]).sort((a, b) => a[0] - b[0]);
    for (const [, c] of inward) components.get(c.id).material = material(c.material ?? steel);
  }
  for (const [made, body] of arrived) give(made, body.material);
  // One that was cut away whole is still there, empty, so what its component was given went to it too.
  for (const [{ component, material: name }, own] of ending) {
    const empty = components.get(component).bRepBodies.toArray().find((b) => b.faces.count === 0 && b.name === own);
    if (empty) give(empty, name);
  }

  // Which document this is, and what was in it, for the pull that brings it back.
  for (const [name, text] of Object.entries(stamp ?? {})) design.attributes.add("Mahito", name, text);
  // And what each component was given, which Fusion does not tell again.
  for (const c of stamp ? outline.components.filter((c) => (c.material || otherSteel) && components.has(c.id)) : []) {
    components.get(c.id).attributes.add("Mahito", "material", material(c.material ?? steel).name);
  }
  // Nor does Fusion know the rule of one without a flange.
  if (stamp) for (const c of sheet.unruled()) components.get(c.id).attributes.add("Mahito", "rule", JSON.stringify(outline.rules.find((r) => r.id === c.rule)));
  // Fusion works the joints out again once a script is done, and a chain that nothing holds can then hang on any of its
  // parts. Undone and driven anew in their order, the joints take the parts to where they are here.
  back();
  const pinned = outline.timeline.filter((f) => f.pins && !f.suppressed).map((f) => [f.name, done.get(f.id), f.pins.at(-1).on]);
  for (const [, part, on] of pinned) if (part.isGrounded !== on) part.isGrounded = on;
  forward();
  const loose = pinned.filter(([, part, on]) => part.isGrounded !== on).map(([name]) => name);
  if (loose.length > 0) notes.push(`${loose.join(", ")}: pinned here and not there, or the other way round. Set their isGrounded there`);
  return { version: app.version, features: outline.timeline.length, notes };
}
