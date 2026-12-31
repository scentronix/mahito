// The sheet metal of a pull. What a flange, unfold or refold is made from can only be read with the timeline rolled to
// just before it: from after it, Fusion tells other edges and faces, without a word.
({ read, kind, list, xyz, far, native, cannot, quantity, face, edge, profile, idOf, drawn }) => {
  const F = adsk.fusion, C = adsk.core;
  // Fusion's member of an enumeration, as the document has it. They are asked for when there is sheet metal, as an older
  // Fusion does not have them.
  const word = (names, value, what) => names()[value] ?? cannot(what);
  const named = (type, words) => () => Object.fromEntries(Object.entries(words).map(([ours, theirs]) => [F[`${type}s`][`${theirs}${type}`], ours]));
  const SIDES = named("FlangeOrientation", { one: "SideOne", two: "SideTwo", centre: "Centered" });
  const POSITIONS = named("BendPositionType", { outside: "Outside", inside: "Inside", start: "StartEdge", tangent: "TangentToSide" });
  const DATUMS = named("FlangeHeightDatumType", { inner: "InnerFaces", outer: "OuterFaces", tangent: "TangentToBend" });

  // --- rules -------------------------------------------------------------------------------------

  const RELIEFS = named("BendReliefShape", { straight: "Straight", tear: "Tear", round: "Round" });
  const TWO = named("TwoBendReliefShape", { round: "Round", square: "Square", tear: "Tear", trim: "TrimToBend", linear: "LinearWeld", arc: "ArcWeld", laser: "LaserWeld" });
  const PLACES = named("TwoBendReliefPlacement", { none: "No", intersection: "Intersection", tangent: "Tangent", vertex: "Vertex" });
  const THREE = named("ThreeBendReliefShape", { none: "NoReplacement", intersection: "Intersection", full: "FullRound", radius: "RoundWithRadius" });
  const rules = [];
  // The id of the rule that a component goes by, if it has one.
  const ruleOf = (component) => {
    const own = read(component, "activeSheetMetalRule");
    if (!own) return undefined;
    const text = (key) => own[key].expression;
    const values = {
      name: own.name, thickness: text("thickness"), k: own.kFactor, radius: text("bendRadius"), gap: text("gap"),
      relief: { shape: word(RELIEFS, own.reliefShape, "a bend relief of a shape of its own"), width: text("reliefWidth"), depth: text("reliefDepth"), remnant: text("reliefRemnant") },
      two: { shape: word(TWO, own.twoBendReliefShape, "a corner relief of a shape of its own"), size: text("twoBendReliefSize"), placement: word(PLACES, own.twoBendReliefPlacement, "a corner relief in a place of its own") },
      three: { shape: word(THREE, own.threeBendReliefShape, "a relief of three bends of a shape of its own"), radius: text("threeBendReliefRadius") },
    };
    return enter(values);
  };
  const enter = (values) => {
    // Two can have one name, so only one that is the same in all is the same.
    const same = JSON.stringify(values), known = rules.find(({ id, ...other }) => JSON.stringify(other) === same);
    if (known) return known.id;
    const id = `r${rules.length + 1}`;
    rules.push({ id, ...values });
    return id;
  };
  // One that the push noted, for a component that has none in Fusion before its first flange.
  const noted = ({ id, ...values }) => {
    const { relief, two, three } = values, units = design.fusionUnitsManager;
    const sizes = [values.thickness, values.radius, values.gap, relief.width, relief.depth, relief.remnant, two.size, three.radius];
    // `Thickness` is the rule's own.
    return sizes.every((text) => units.isValidExpression(text.replace(/\bThickness\b/g, "1 cm"), "cm")) ? enter(values) : undefined;
  };

  // --- features ----------------------------------------------------------------------------------

  const usual = (f) => {
    for (const more of ["bendReliefOverride", "twoBendCornerOverride", "threeBendCornerOverride"]) {
      if (read(read(f, more), "isOverridden")) cannot("a flange with a relief of its own");
    }
    const own = read(f, "bendRadiusOverride");
    return read(own, "isOverridden") ? { radius: quantity(own.bendRadius) } : {};
  };
  const width = (one) => {
    const W = F.FlangeWidthTypes, how = one.widthType;
    if (how === W.FullEdgeWidthFlangeWidthType) return "full";
    if (how === W.SymmetricFlangeWidthType) return { symmetric: quantity(one.width) };
    if (how === W.TwoSidedFlangeWidthType) return { sides: [quantity(one.distanceOne), quantity(one.distanceTwo)] };
    // From a plane or a point it has no offsets to read.
    if (how === W.TwoOffsetsFlangeWidthType && read(one, "offsetOne") && read(one, "offsetTwo")) return { offsets: [quantity(one.offsetOne), quantity(one.offsetTwo)] };
    return cannot("a flange with a width of another kind");
  };
  const size = (v) => Math.hypot(...v), dot = (a, b) => a.reduce((sum, v, i) => sum + v * b[i], 0);
  const plus = (a, b, k = 1) => a.map((v, i) => v + k * b[i]), cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const unit = (v) => v.map((x) => x / size(v));
  const NEAR = 1e-5;

  // The lines and arcs of a sketch that a contour flange goes along, which Fusion does not tell. A line has a face of the
  // sheet on it, or half the thickness beside it on both sides, and so has an arc. `sheet` has the faces of the flange.
  const along = (sketch, sheet, side, thickness) => {
    const normal = xyz(sketch.xDirection.crossProduct(sketch.yDirection)), found = [];
    const off = side === "centre" ? [thickness / 2, -thickness / 2] : [0];
    for (const curve of [...list(sketch.sketchCurves.sketchLines), ...list(sketch.sketchCurves.sketchArcs)]) {
      if (curve.isConstruction) continue;
      const on = curve.worldGeometry, [a, b] = [xyz(on.startPoint), xyz(on.endPoint)];
      let has;
      if (kind(curve) === "SketchLine") {
        const way = unit(plus(b, a, -1)), across = cross(way, normal), long = far(a, b);
        has = (by) => sheet.some(({ plane, at }) => {
          if (!plane || Math.abs(Math.abs(dot(plane, across)) - 1) > NEAR) return false;
          const from = plus(at, a, -1), t = dot(from, way);
          return Math.abs(dot(from, across) - by) < NEAR && t > -NEAR && t < long + NEAR;
        });
      } else {
        const middle = xyz(on.center), spread = plus(plus(a, middle, -1), plus(b, middle, -1));
        has = (by) => sheet.some(({ round, at }) => {
          if (!round || Math.abs(Math.abs(dot(round.axis, normal)) - 1) > NEAR || Math.abs(round.radius - on.radius - by) > NEAR) return false;
          const from = plus(round.origin, middle, -1), out = plus(at, middle, -1);
          return size(plus(from, normal, -dot(from, normal))) < NEAR && (size(spread) < NEAR || dot(out, spread) > 0);
        });
      }
      if (off.every(has)) found.push({ curve, a, b });
    }
    // One after the other, each from where the one before it ends.
    const ends = found.flatMap(({ a, b }) => [a, b]), alone = (p) => ends.filter((q) => far(p, q) < NEAR).length === 1;
    const first = found.find(({ a, b }) => alone(a) || alone(b));
    if (first === undefined) return undefined;
    const path = [first];
    let at = alone(first.a) ? first.b : first.a;
    for (;;) {
      const next = found.find((it) => !path.includes(it) && (far(it.a, at) < NEAR || far(it.b, at) < NEAR));
      if (next === undefined) break;
      at = far(next.a, at) < NEAR ? next.b : next.a;
      path.push(next);
    }
    return path.length === found.length ? path.map(({ curve }) => curve) : undefined;
  };
  const contour = (component, f, how) => {
    const side = word(SIDES, how.orientation, "a flange to a side of its own"), item = f.timelineObject;
    const thickness = component.activeSheetMetalRule.thickness.value;
    item.rollTo(false);
    const sheet = list(f.bodies).flatMap((b) => list(native(b).faces)).map((one) => {
      const shape = one.geometry, at = xyz(one.pointOnFace), type = shape.surfaceType;
      if (type === C.SurfaceTypes.PlaneSurfaceType) return { at, plane: xyz(shape.normal) };
      return type === C.SurfaceTypes.CylinderSurfaceType ? { at, round: { axis: xyz(shape.axis), origin: xyz(shape.origin), radius: shape.radius } } : { at };
    });
    item.rollTo(true);
    const paths = [];
    for (const s of list(component.sketches)) {
      const path = drawn.has(idOf(s)) && along(s, sheet, side, thickness);
      if (path) paths.push({ sketch: idOf(s), curves: path.map((c) => drawn.get(idOf(s)).curve(c)) });
    }
    if (paths.length !== 1) cannot(`a contour flange whose lines cannot be told, as ${paths.length === 0 ? "no sketch has them" : "more than one sketch has them"}`);
    const D = F.FlangeDirections, one = quantity(how.distance);
    const reach = how.direction === D.OneSideFlangeDirection ? { one } : how.direction === D.SymmetricFlangeDirection ? { symmetric: one } : { sides: [one, quantity(how.distanceTwo)] };
    return { type: "sheet", makes: "contour", ...paths[0], side, reach, ...usual(f) };
  };

  const READ = {
    FlangeFeature(component, f) {
      const T = F.FlangeFeatureDefinitionTypes, how = f.definition;
      if (f.definitionType === T.BaseFlangeFeatureDefinitionType) {
        return { type: "sheet", makes: "base", profiles: list(how.profiles).map(profile), side: word(SIDES, how.orientation, "a flange to a side of its own") };
      }
      if (f.definitionType === T.ContourFlangeFeatureDefinitionType) return contour(component, f, how);
      if (f.definitionType !== T.EdgeFlangeFeatureDefinitionType) cannot("a flange of a kind of its own");
      if (how.extentType !== F.FlangeExtentTypes.DistanceFlangeExtentType) cannot("a flange up to an object");
      return {
        type: "sheet", makes: "edge", edges: list(how.edgeDefinitions).map((one) => ({ edge: edge(one.edge), width: width(one) })),
        distance: quantity(how.distance), angle: quantity(how.angle), position: word(POSITIONS, how.bendPositionType, "a bend in a place of its own"),
        datum: word(DATUMS, how.heightDatumType, "a height from a place of its own"), flipped: how.isFlipped, mitred: how.isMiteredCorners, ...usual(f),
      };
    },
    HemFeature(component, f) {
      const T = F.HemFeatureDefinitionTypes, how = f.definition, HEMS = { flat: ["length"], open: ["length", "gap"], rolled: ["radius", "angle"], teardrop: ["radius", "length", "gap"], rope: ["length", "gap", "radius"], double: ["gap", "length", "setback"] };
      const shape = Object.keys(HEMS).find((name) => T[`${name[0].toUpperCase()}${name.slice(1)}HemFeatureDefinitionType`] === f.definitionType) ?? cannot("a hem of a kind of its own");
      if (usual(f).radius) cannot("a hem with a bend radius of its own");
      return {
        type: "sheet", makes: "hem", edge: edge(how.hemEdge), shape: { [shape]: Object.fromEntries(HEMS[shape].map((key) => [key, quantity(how[key])])) },
        position: word(POSITIONS, how.bendPositionType, "a bend in a place of its own"), flipped: how.isFlipped,
      };
    },
    UnfoldFeature(component, f) {
      const it = { type: "sheet", makes: "unfold", still: face(f.stationaryFace) };
      if (f.isUnfoldAllBends) return it;
      // Of a bend both sides are told: about one axis, a thickness apart, and beside each other. Others on that axis stay.
      const bends = [], thickness = component.activeSheetMetalRule.thickness.value;
      for (const one of list(f.bendFaces)) {
        const { axis, origin, radius } = one.geometry, way = xyz(axis), long = (it) => {
          const all = list(it.vertices).map((v) => dot(way, xyz(v.geometry)));
          return [Math.min(...all), Math.max(...all)];
        };
        const [from, to] = long(one), other = (it) => {
          const { axis: along, origin: at, radius: wide } = it.geometry, by = plus(xyz(origin), xyz(at), -1), [low, high] = long(it);
          return Math.abs(Math.abs(dot(way, xyz(along))) - 1) < NEAR && size(plus(by, way, -dot(by, way))) < NEAR
            && Math.abs(Math.abs(radius - wide) - thickness) < NEAR && Math.min(to, high) - Math.max(from, low) > NEAR;
        };
        if (!bends.some(other)) bends.push(one);
      }
      if (bends.length === 0) cannot("an unfold whose bends cannot be told");
      return { ...it, bends: bends.map(face) };
    },
    RefoldFeature: (component, f) => ({ type: "sheet", makes: "refold", unfold: idOf(f.unfoldFeature) }),
  };
  return { READ, ruleOf, noted, rules };
}
