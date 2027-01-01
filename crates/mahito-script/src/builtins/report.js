// Reading a design: what `ma inspect` and `ma measure` answer, and the digest an edit's report is
// made from. Works on any host with the API's shape, and on a design in any state: whatever does
// not apply is left out, because one odd object must not cost the whole report.
(() => {
  const H = __mh;
  const nothing = (v) => v === undefined || v === null;
  const read = (target, ...path) => {
    for (const name of path) {
      if (nothing(target) || target.__h === undefined) return undefined;
      target = H.peek(target.__h, name);
    }
    return nothing(target) ? undefined : target;
  };
  const list = (c) => (nothing(c) ? [] : Array.isArray(c) ? c : c.toArray().filter((item) => item !== null));
  const count = (c) => (nothing(c) ? 0 : c.length);
  const text = (v) => (v === undefined ? "" : String(v).trim());
  const round = (v, digits = 6) => (typeof v === "number" ? Number(v.toFixed(digits)) : v);
  const names = (E, suffix) => Object.fromEntries(
    Object.getOwnPropertyNames(Object.getPrototypeOf(E))
      .filter((n) => n.endsWith(suffix)).map((n) => [E[n], n.slice(0, -suffix.length)]));
  const C = adsk.core, F = adsk.fusion;
  const HEALTH = ["healthy", "warning", "error", "suppressed", "rolled back", "unknown"];
  const JOINTS = ["rigid", "revolute", "slider", "cylindrical", "pin-slot", "planar", "ball"];
  const TOOLPATH = ["valid", "out of date", "suppressed", "no toolpath"];
  const SETUPS = ["milling", "turning", "cutting", "additive"];

  const RULE = ["thickness", "kFactor", "bendRadius", "gap", "reliefShape", "reliefWidth", "reliefDepth", "reliefRemnant",
    "twoBendReliefShape", "twoBendReliefSize", "twoBendReliefPlacement", "threeBendReliefShape", "threeBendReliefRadius"];

  const need = () => {
    if (nothing(design)) H.fail("NO_DESIGN", "The document has no design to look at.");
    return design;
  };
  const components = () => list(read(need(), "allComponents"));
  const timeline = () => (nothing(design) || read(design, "designType") !== 1 ? undefined : read(design, "timeline"));

  const span = (box) => {
    const low = read(box, "minPoint"), high = read(box, "maxPoint");
    if (low === undefined || high === undefined || high.x < low.x) return null; // an empty design's box is inside out
    const a = [low.x, low.y, low.z], b = [high.x, high.y, high.z];
    return { min: a.map((v) => round(v)), max: b.map((v) => round(v)), size_mm: a.map((v, i) => round((b[i] - v) * 10, 4)) };
  };
  // What a body says of itself in Fusion can be off by several per cent. An empty one, which a cut can
  // leave there, has nothing to work out.
  const exact = (b) => (count(read(b, "faces")) > 0 && read(b, "isSolid")
    ? b.getPhysicalProperties(F.CalculationAccuracy.VeryHighCalculationAccuracy) : read(b, "physicalProperties"));
  const kgPerM3 = (material) => {
    try { return read(material.materialProperties.itemById("structural_Density"), "value"); } catch { return undefined; }
  };
  // Fusion's plain box is a little larger than what is in it.
  const extent = (of) => span(read(of, "preciseBoundingBox") ?? read(of, "boundingBox"));
  const listing = (items, limit, describe) => {
    const out = { count: items.length, items: items.slice(0, limit).map(describe) };
    if (items.length > limit) out.truncated = `showing ${limit} of ${items.length}; raise limit to see more`;
    return out;
  };

  // --- what an edit is compared by ---------------------------------------------------------

  function digest() {
    if (nothing(design) || read(design, "isValid") === false) return null;
    const all = components();
    const sum = (what) => all.reduce((n, c) => n + count(read(c, what)), 0);
    const out = {
      components: all.length,
      occurrences: count(read(design, "rootComponent", "allOccurrences")),
      bodies: sum("bRepBodies"),
      sketches: sum("sketches"),
      parameters: count(read(design, "allParameters")),
    };
    if (!nothing(cam)) {
      const operations = list(read(cam, "allOperations"));
      out.setups = count(read(cam, "setups"));
      out.operations = operations.length;
      out.toolpaths = operations.filter((o) => read(o, "hasToolpath") && read(o, "isToolpathValid")).length;
      out.nc_programs = count(read(cam, "ncPrograms"));
    }
    // Reading them all takes a while in a design that has thousands.
    if (out.parameters <= 1000) {
      out.expressions = Object.fromEntries(list(read(design, "allParameters")).map((p) => [p.name, read(p, "expression")]));
      const ruled = (of, rule) => {
        for (const key of RULE) out.expressions[`${of}.${key}`] = read(rule, key, "expression") ?? read(rule, key);
      };
      for (const c of all) {
        for (const kind of ["rectangularPatternFeatures", "circularPatternFeatures"]) {
          for (const f of list(read(c, "features", kind))) out.expressions[`${read(f, "name")}.suppressedElementsIds`] = String(read(f, "suppressedElementsIds") ?? "") || "none";
        }
        const rule = read(c, "activeSheetMetalRule");
        if (rule === undefined) continue;
        const of = `${c.name}.activeSheetMetalRule`;
        out.expressions[of] = read(rule, "name");
        ruled(of, rule);
      }
      for (const rule of list(read(design, "designSheetMetalRules"))) if (!read(rule, "isUsed")) ruled(`the rule ${read(rule, "name")}`, rule);
    }
    // The one from before comes back as JSON, which has no `undefined`.
    out.densities = Object.fromEntries(list(read(design, "materials")).map((m) => [read(m, "name"), kgPerM3(m) ?? null]));
    if (out.bodies <= 1000) {
      out.made_of = {};
      for (const c of all) {
        for (const b of list(read(c, "bRepBodies"))) {
          const name = (c.equals(design.rootComponent) ? "" : `${read(c, "name")}/`) + read(b, "name");
          let key = name;
          for (let n = 2; key in out.made_of; n += 1) key = `${name} (${n})`;
          out.made_of[key] = read(b, "material", "name") ?? null;
        }
      }
    }
    const line = timeline();
    if (line !== undefined) {
      // Fusion pads an occurrence's name with a space: " base:1".
      const features = list(line).map((item) => text(read(item, "name")));
      out.timeline = features.length;
      out.features = features;
    }
    return out;
  }

  function issues() {
    return list(timeline())
      .map((item, index) => ({ index, name: text(read(item, "name")), state: read(item, "healthState"), item }))
      .filter((f) => f.state === 1 || f.state === 2).slice(0, 50)
      .map(({ item, state, ...rest }) => ({ ...rest, state: HEALTH[state], message: text(read(item, "errorOrWarningMessage")) }));
  }

  // What differs from an earlier digest: {bodies: "+1", added: ["Extrude2"], set: {width: "40 mm -> 6 cm"},
  // materials: {PLA: "added, 1240 kg/m³"}, made_of: {Body1: "Steel -> PLA"}}.
  function changes({ before } = {}) {
    const after = digest(), changed = {};
    if (before && after) {
      for (const [key, value] of Object.entries(after)) {
        const delta = typeof value === "number" ? value - (before[key] ?? 0) : 0;
        if (delta !== 0) changed[key] = (delta > 0 ? "+" : "") + delta;
      }
      const was = new Set(before.features), now = new Set(after.features);
      const added = (after.features ?? []).filter((n) => !was.has(n));
      const removed = (before.features ?? []).filter((n) => !now.has(n));
      if (added.length > 0) changed.added = added.slice(0, 40);
      if (removed.length > 0) changed.removed = removed.slice(0, 40);
      const old = before.expressions ?? {}, set = Object.entries(after.expressions ?? {})
        .filter(([name, value]) => name in old && old[name] !== value).slice(0, 40);
      if (set.length > 0) changed.set = Object.fromEntries(set.map(([name, value]) => [name, `${old[name]} -> ${value}`]));
      const had = before.densities ?? {}, has = after.densities ?? {}, of = (v) => `${v ?? "?"} kg/m³`;
      const materials = [...new Set([...Object.keys(had), ...Object.keys(has)])].filter((name) => had[name] !== has[name] || !(name in had && name in has));
      const told = (name) => (!(name in had) ? `added, ${of(has[name])}` : !(name in has) ? "removed" : `${of(had[name])} -> ${of(has[name])}`);
      if (materials.length > 0) changed.materials = Object.fromEntries(materials.slice(0, 40).map((name) => [name, told(name)]));
      const madeBefore = before.made_of ?? {};
      const other = Object.entries(after.made_of ?? {}).filter(([body, name]) => body in madeBefore && madeBefore[body] !== name);
      if (other.length > 0) changed.made_of = Object.fromEntries(other.slice(0, 40).map(([body, name]) => [body, `${madeBefore[body] ?? "?"} -> ${name ?? "?"}`]));
    }
    return { changed, issues: nothing(design) ? [] : issues() };
  }

  // --- inspect -----------------------------------------------------------------------------

  const inEvery = (what) => components().flatMap((component) =>
    list(read(component, what)).map((item) => ({ component: read(component, "name"), item })));
  // The root's list that reaches into every component, or its own where there is no such list.
  const gathered = (all, own) => list(read(design.rootComponent, all) ?? read(design.rootComponent, own));

  const parameter = (p) => {
    const out = { name: p.name, expression: read(p, "expression"), value: round(read(p, "value")), unit: read(p, "unit") ?? "" };
    if (read(p, "comment")) out.comment = p.comment;
    return out;
  };

  // Mahito cannot tell it of every piece and copy.
  const sheetMetal = (b) => {
    try { return b.isSheetMetal ? { sheet_metal: true } : {} } catch { return { sheet_metal: "not known" } }
  };
  const sheetRule = (c) => {
    const rule = read(c, "activeSheetMetalRule");
    if (rule === undefined) return {};
    return { sheet_metal_rule: {
      name: read(rule, "name"), thickness: round(read(rule, "thickness", "value")),
      bend_radius: round(read(rule, "bendRadius", "value")), k_factor: read(rule, "kFactor"),
    } };
  };

  const joint = (j) => {
    const motion = read(j, "jointMotion");
    const out = {
      name: read(j, "name"),
      type: JOINTS[read(motion, "jointType")] ?? "unknown",
      component: read(j, "parentComponent", "name"),
      one: read(j, "occurrenceOne", "fullPathName") ?? null,
      two: read(j, "occurrenceTwo", "fullPathName") ?? null,
      health: HEALTH[read(j, "healthState") ?? 0] ?? "unknown",
    };
    for (const [key, name] of [["angle", "rotationValue"], ["slide", "slideValue"], ["pitch", "pitchValue"], ["yaw", "yawValue"], ["roll", "rollValue"]]) {
      const v = read(motion, name);
      if (v !== undefined) out[key] = round(v);
    }
    for (const [key, name] of [["angle_limits", "rotationLimits"], ["slide_limits", "slideLimits"]]) {
      const limits = read(motion, name);
      const end = (which) => (read(limits, `is${which}ValueEnabled`) ? round(read(limits, `${which.toLowerCase()}Value`)) : null);
      const range = [end("Minimum"), end("Maximum")];
      if (range.some((v) => v !== null)) out[key] = range;
    }
    for (const [key, name] of [["suppressed", "isSuppressed"], ["locked", "isLocked"], ["flipped", "isFlipped"]]) {
      if (read(j, name)) out[key] = true;
    }
    return out;
  };

  // A tapped hole's thread is a feature of its own there, that goes by the hole.
  const threads = () => components().flatMap((c) => list(read(c, "features", "threadFeatures")).map((t) => {
    const info = read(t, "threadInfo"), hole = read(t, "hole", "name"), axis = read(list(read(t, "faces"))[0], "geometry", "axis");
    const out = {
      name: read(t, "name"), component: read(c, "name"), ...(hole === undefined ? {} : { hole }),
      type: read(info, "threadType"), designation: read(info, "threadDesignation"), class: read(info, "threadClass"),
      inside: read(info, "isInternal"), diameter: round(read(info, read(info, "isInternal") ? "minorDiameter" : "majorDiameter")), hand: read(info, "isRightHanded") === false ? "left" : "right", full_length: read(t, "isFullLength"),
    };
    if (read(t, "isSuppressed") || read(t, "hole", "isSuppressed")) out.suppressed = true;
    if (out.full_length) return out;
    out.length = round(read(t, "threadLength", "value")); out.offset = round(read(t, "threadOffset", "value"));
    // The way out of the end it starts at. A hole's is always at the top.
    if (hole === undefined && axis !== undefined) out.from = [axis.x, axis.y, axis.z].map((v) => round(read(t, "threadLocation") === 1 ? -v : v) + 0);
    return out;
  }));

  // Where Fusion has the origin of a plane or an axis is only where it draws it, so what is told is the
  // place on it nearest to the component's origin.
  const construction = () => components().flatMap((c) =>
    [["plane", "constructionPlanes", "normal"], ["axis", "constructionAxes", "direction"], ["point", "constructionPoints"]].flatMap(([kind, all, heading]) =>
      list(read(c, all)).map((item) => {
        const how = text(read(item, "definition", "objectType")).replace(/^.*::Construction(Plane|Axis|Point)|Definition$/g, "");
        const out = { name: read(item, "name"), component: read(c, "name"), kind, by: how.replace(/\B([A-Z])/g, " $1").toLowerCase() };
        if (read(item, "timelineObject", "isSuppressed")) return { ...out, suppressed: true };
        const g = read(item, "geometry"), xyz = (p) => [p.x, p.y, p.z], tidy = (a) => a.map((v) => round(v) + 0);
        if (g === undefined) return out;
        if (kind === "point") return { ...out, at: tidy(xyz(g)) };
        const o = xyz(g.origin), d = xyz(g[heading]), along = o.reduce((sum, v, i) => sum + v * d[i], 0);
        return { ...out, [heading]: tidy(d), at: tidy(kind === "plane" ? d.map((v) => v * along) : o.map((v, i) => v - d[i] * along)) };
      })));

  const tool = (t) => {
    const parameters = read(t, "parameters");
    const value = (name) => {
      try { return parameters.itemByName(name).value.value; } catch { return undefined; } // not every tool has each
    };
    const diameter = value("tool_diameter");
    return {
      description: value("tool_description"), type: value("tool_type"), number: value("tool_number"),
      ...(typeof diameter === "number" ? { diameter_mm: round(diameter * 10, 4) } : {}),
    };
  };
  const operation = (o) => {
    const out = {
      name: read(o, "name"), setup: read(o, "parentSetup", "name"), strategy: read(o, "strategy"),
      toolpath: TOOLPATH[read(o, "operationState")] ?? "unknown",
    };
    const t = read(o, "tool");
    if (t !== undefined) out.tool = tool(t);
    for (const [key, flag] of [["warning", "hasWarning"], ["error", "hasError"]]) {
      if (read(o, flag) !== false && text(read(o, key))) out[key] = text(read(o, key));
    }
    return out;
  };

  const SECTIONS = {
    summary() {
      const { features, expressions, densities, made_of, ...counts } = digest();
      counts.user_parameters = count(read(design, "userParameters"));
      counts.joints = gathered("allJoints", "joints").length;
      const out = {
        saved: read(doc, "isSaved") ?? false, modified: read(doc, "isModified") ?? false,
        design_type: read(design, "designType") === 1 ? "parametric" : "direct",
        display_units: read(design, "unitsManager", "defaultLengthUnits"),
        root: read(design, "rootComponent", "name"),
        active_component: read(design, "activeComponent", "name"),
        counts, bounding_box: extent(read(design, "rootComponent")), issues: issues().length,
      };
      const line = timeline(), marker = read(line, "markerPosition");
      if (line !== undefined && marker !== undefined && marker !== line.count) {
        out.timeline_marker = `rolled back to ${marker} of ${line.count}: new features go there, not at the end`;
      }
      const editing = read(design, "activeEditObject"), kind = text(read(editing, "objectType")).replace(/::/g, ".");
      if (kind && kind !== "adsk.fusion.Component") out.editing = { type: kind, name: read(editing, "name") };
      return out;
    },
    components: (limit) => ({
      ...listing(components(), limit, (c) => ({
        name: read(c, "name"), root: c.equals(design.rootComponent), bodies: count(read(c, "bRepBodies")),
        sketches: count(read(c, "sketches")), joints: count(read(c, "joints")),
        children: list(read(c, "occurrences")).slice(0, 50).map((o) => read(o, "name")), ...sheetRule(c),
      })),
      occurrences: listing(list(read(design, "rootComponent", "allOccurrences")), limit, (o) => ({
        path: read(o, "fullPathName"), component: read(o, "component", "name"), visible: read(o, "isLightBulbOn") ?? true,
        grounded: read(o, "isGroundToParent") ?? read(o, "isGrounded") ?? false,
      })),
    }),
    bodies: (limit) => listing(inEvery("bRepBodies"), limit, ({ component, item: b }) => {
      const props = exact(b);
      return {
        name: read(b, "name"), component, solid: read(b, "isSolid") ?? false, visible: read(b, "isLightBulbOn") ?? true,
        volume_cm3: round(read(props, "volume") ?? read(b, "volume")), area_cm2: round(read(props, "area") ?? read(b, "area")),
        faces: count(read(b, "faces")), edges: count(read(b, "edges")), bounding_box: extent(b),
        material: read(b, "material", "name"), mass_kg: round(read(props, "mass"), 9), ...sheetMetal(b),
      };
    }),
    materials(limit) {
      const bodies = standing().map((b) => {
        const props = exact(b);
        return { material: read(b, "material"), mass: read(props, "mass") ?? 0, centre: read(props, "centerOfMass") };
      });
      const weight = (some) => some.reduce((sum, b) => sum + b.mass, 0), whole = weight(bodies);
      const middle = (axis) => round(bodies.reduce((sum, b) => sum + b.mass * (b.centre?.[axis] ?? 0), 0) / whole);
      const library = list(read(list(read(app, "materialLibraries")).find((l) => read(l, "name") === "Mahito"), "materials"));
      const { items, ...more } = listing(library, limit, (m) => [m.name, kgPerM3(m)]);
      return {
        mass_kg: round(whole, 9), centre: whole > 0 ? ["x", "y", "z"].map(middle) : null,
        ...listing(list(read(design, "materials")), limit, (m) => {
          const own = bodies.filter((b) => b.material !== undefined && b.material.equals(m));
          return { name: read(m, "name"), kg_per_m3: kgPerM3(m), bodies: own.length, mass_kg: round(weight(own), 9) };
        }),
        ...(library.length > 0 ? { library: { ...more, kg_per_m3: Object.fromEntries(items) } } : {}),
      };
    },
    sketches: (limit) => listing(inEvery("sketches"), limit, ({ component, item: s }) => ({
      name: read(s, "name"), component, visible: read(s, "isLightBulbOn") ?? true,
      plane: read(s, "referencePlane", "name") ?? text(read(s, "referencePlane", "objectType")).replace(/::/g, "."),
      curves: count(read(s, "sketchCurves")), profiles: count(read(s, "profiles")),
      dimensions: count(read(s, "sketchDimensions")), fully_constrained: read(s, "isFullyConstrained"),
    })),
    construction: (limit) => listing(construction(), limit, (it) => it),
    parameters(limit) {
      const user = list(read(design, "userParameters")), own = new Set(user.map((p) => p.name));
      const model = list(read(design, "allParameters")).filter((p) => !own.has(p.name)).map((p) => F.ModelParameter.cast(p) ?? p);
      return {
        user: listing(user, limit, parameter),
        model: listing(model, limit, (p) => ({ ...parameter(p), role: read(p, "role") ?? "", feature: read(p, "createdBy", "name") })),
      };
    },
    threads: (limit) => listing(threads(), limit, (t) => t),
    joints: (limit) => ({
      joints: listing(gathered("allJoints", "joints"), limit, joint),
      as_built: listing(gathered("allAsBuiltJoints", "asBuiltJoints"), limit, joint),
      rigid_groups: listing(gathered("allRigidGroups", "rigidGroups"), limit, (g) => ({
        name: read(g, "name"), component: read(g, "parentComponent", "name"),
        occurrences: list(read(g, "occurrences")).slice(0, 50).map((o) => read(o, "fullPathName")),
      })),
    }),
    cam(limit) {
      if (nothing(cam)) return { enabled: false };
      return {
        enabled: true,
        setups: listing(list(read(cam, "setups")), limit, (s) => ({
          name: read(s, "name"), type: SETUPS[read(s, "operationType")] ?? "unknown",
          operations: listing(list(read(s, "allOperations")), limit, operation),
        })),
        nc_programs: listing(list(read(cam, "ncPrograms")), limit, (p) => ({
          name: read(p, "name"), post: read(p, "postConfiguration", "description"),
        })),
      };
    },
    timeline(limit) {
      const line = timeline();
      if (line === undefined) return { count: 0, items: [], note: "a direct-modelling design has no timeline" };
      const all = list(line), first = Math.max(0, all.length - limit); // the end is where the work is
      const out = {
        count: all.length, marker: read(line, "markerPosition"),
        items: all.slice(first).map((item, i) => ({
          index: first + i, name: text(read(item, "name")),
          type: text(read(item, "entity", "objectType")).replace(/::/g, ".") || (read(item, "isGroup") ? "group" : null),
          health: HEALTH[read(item, "healthState") ?? 0] ?? "unknown",
          ...(read(item, "isSuppressed") ? { suppressed: true } : {}), ...(read(item, "isRolledBack") ? { rolled_back: true } : {}),
        })),
      };
      if (first > 0) out.truncated = `showing the last ${limit} of ${all.length}; raise limit to see more`;
      return out;
    },
    issues: (limit) => listing(issues(), limit, (f) => f),
    selection: (limit) => listing(nothing(ui) ? [] : list(read(ui, "activeSelections")), limit, (s) => {
      const entity = read(s, "entity");
      return {
        type: text(read(entity, "objectType")).replace(/::/g, "."), name: read(entity, "name"),
        component: read(entity, "parentComponent", "name"), body: read(entity, "body", "name"),
      };
    }),
  };

  function inspect(params = {}) {
    need();
    const asked = typeof params === "string" || Array.isArray(params) ? params : params.what ?? "summary";
    const out = { document: read(doc, "name"), units: "cm and radians; size_mm is millimetres" };
    for (const name of typeof asked === "string" ? asked.split(",").map((s) => s.trim()) : asked) {
      if (SECTIONS[name] === undefined) throw new Error(`There is no section '${name}'. There are: ${Object.keys(SECTIONS).join(", ")}.`);
      out[name] = SECTIONS[name](Math.max(1, params.limit ?? 100));
    }
    return out;
  }

  // --- measure -----------------------------------------------------------------------------

  // Every body where it stands in the assembly, in terms any correct kernel agrees on. `each_face`
  // adds every face by itself, which is what two bodies are compared by. A face that is `free` has an
  // edge of another kind than these, and Fusion's area and centre of it are rough.
  const EXACT = ["Line3D", "Arc3D", "Circle3D", "Ellipse3D", "EllipticalArc3D"];
  function measure({ each_face = false } = {}) {
    const root = need().rootComponent;
    const surfaces = names(C.SurfaceTypes, "SurfaceType"), curves = names(C.Curve3DTypes, "CurveType");
    const tally = (kinds) => {
      const out = {};
      for (const kind of kinds.sort()) out[kind] = (out[kind] ?? 0) + 1;
      return out;
    };
    const xyz = (p) => [p.x, p.y, p.z];
    const dot = (a, b) => a.reduce((sum, v, i) => sum + v * b[i], 0), add = (a, b, k) => a.map((v, i) => v + b[i] * k);
    // The plane, or the axis and the radii. A cone is told by its tip and the way it opens, because
    // programs differ in where on the axis they describe it, and in which direction.
    // Any other surface is told by points of the face, and a B-spline by what it is made of too: two
    // programs can make the same one with other parameters.
    const shape = (f, kind, g) => {
      const at = f.evaluator, box = at.parametricRange(), low = box.minPoint, high = box.maxPoint, steps = [0.1, 0.3, 0.5, 0.7, 0.9];
      const places = steps.flatMap((i) => steps.map((j) => C.Point2D.create(low.x + (high.x - low.x) * i, low.y + (high.y - low.y) * j)));
      const on = places.filter((p) => at.isParameterOnFace(p));
      const out = { points: [xyz(f.pointOnFace), ...(on.length > 0 ? list(at.getPointsAtParameters(on)[1]).map(xyz) : [])] };
      if (kind !== "Nurbs") return out;
      const rational = (g.propertiesU & 8) !== 0 || (g.propertiesV & 8) !== 0;
      return {
        ...out, degree: [g.degreeU, g.degreeV], knots: [list(g.knotsU), list(g.knotsV)], control: list(g.controlPoints).map(xyz),
        ...(rational ? { weights: list(g.getData()[8]) } : {}),
      };
    };
    const surface = (f, kind) => {
      const g = f.geometry, at = read(g, "origin") && xyz(g.origin), along = read(g, "axis") && xyz(g.axis);
      if (kind === "Plane") return { at, along: xyz(g.normal), sizes: [] };
      if (kind === "Cylinder") return { at, along, sizes: [g.radius] };
      if (kind === "Sphere") return { at, along: [0, 0, 1], sizes: [g.radius] };
      if (kind === "Torus") return { at, along, sizes: [g.majorRadius, g.minorRadius] };
      if (kind !== "Cone") return shape(f, kind, g);
      const off = add(xyz(f.pointOnFace), at, -1), out = add(off, along, -dot(off, along)), half = Math.abs(g.halfAngle);
      const normal = xyz(f.evaluator.getNormalAtPoint(f.pointOnFace)[1]); // leans away from the way it opens
      const opens = -Math.sign(dot(normal, along) * dot(normal, out));
      return { at: add(at, along, (-opens * g.radius) / Math.tan(half)), along: along.map((v) => v * opens), sizes: [half] };
    };
    // Which faces change when a thread gets wider, one entry for each edge: [the thread's radius, how much
    // the area changes for each centimetre]. They are the thread itself and those next to it. A chamfer or
    // fillet moves along with it, so those next to that change too.
    const radii = each_face ? [...new Set(threads().map((t) => t.diameter / 2))] : [];
    const beside = (faces, kind) => {
      const out = faces.map(() => []);
      const along = (e, one, other) => {
        const [a, b] = [one, other].map((f) => xyz(f.evaluator.getNormalAtPoint(e.pointOnEdge)[1]));
        const lean = Math.sqrt(Math.max(0, 1 - dot(a, b) ** 2));
        return lean < 0.01 ? e.length : e.length / lean; // a fillet goes on without a bend
      };
      const over = (f) => list(f.edges).flatMap((e) => list(e.faces).filter((g) => !g.equals(f)).map((g) => [e, g]));
      const at = (f) => out[faces.findIndex((g) => g.equals(f))];
      for (const f of radii.length > 0 ? faces : []) {
        const radius = kind(f) === "Cylinder" ? radii.find((r) => Math.abs(r - f.geometry.radius) < 2e-6) : undefined;
        if (radius === undefined) continue;
        for (const [e, g] of over(f)) {
          const much = [radius, along(e, f, g)];
          at(f)?.push(much); at(g)?.push(much);
          if (["Cone", "Torus"].includes(kind(g))) for (const [e2, h] of over(g)) if (!h.equals(f)) at(h)?.push([radius, e2.length]);
        }
      }
      return out;
    };
    const each = (kind) => (f) => ({
      kind: kind(f), surface: surface(f, kind(f)), area: f.area, centre: xyz(f.centroid),
      free: list(f.edges).some((e) => e.geometry !== null && !EXACT.includes(curves[e.geometry.curveType])),
    });
    const one = (path) => (b) => {
      const faces = list(b.faces), kind = (f) => surfaces[f.geometry.surfaceType];
      const props = exact(b), centre = read(props, "centerOfMass"), box = extent(b);
      return {
        body: path + b.name, volume: read(props, "volume") ?? b.volume, area: read(props, "area") ?? b.area,
        centre: centre === undefined ? null : xyz(centre), min: box?.min, max: box?.max,
        material: read(b, "material", "name"), mass: read(props, "mass"),
        faces: tally(faces.map(kind)),
        ...(each_face ? { each_face: beside(faces, kind).map((beside, i) => ({ ...each(kind)(faces[i]), ...(beside.length > 0 ? { beside } : {}) })) } : {}),
        // A cone's tip counts as an edge in Fusion, one with no curve and no length.
        edges: tally(list(b.edges).filter((e) => e.geometry !== null).map((e) => curves[e.geometry.curveType])),
      };
    };
    return [
      ...list(root.bRepBodies).map(one("")),
      ...list(read(root, "allOccurrences")).flatMap((o) => list(o.bRepBodies).map(one(o.fullPathName + "/"))),
    ];
  }

  // --- interference and clearance ------------------------------------------------------------

  // The name `measure` has for a body, and the path of an occurrence: `lid:1/Body1` and `lid:1`.
  const called = (thing) => {
    const path = read(thing, "fullPathName") ?? read(thing, "assemblyContext", "fullPathName");
    if (F.Occurrence.cast(thing) !== null) return path;
    return (path === undefined ? "" : path + "/") + read(thing, "name");
  };
  const placed = () => list(read(need(), "rootComponent", "allOccurrences"));
  const standing = () => [need().rootComponent, ...placed()].flatMap((o) => list(o.bRepBodies));
  const within = (thing) => {
    if (F.Occurrence.cast(thing) === null) return [thing];
    const name = called(thing);
    return standing().filter((b) => [name + "/", name + "+"].some((start) => called(b).startsWith(start)));
  };

  // A body or an occurrence, from itself or its name. A component's name will do if it is in one place.
  function part(given) {
    if (typeof given !== "string") {
      const body = F.BRepBody.cast(given);
      if (body === null && F.Occurrence.cast(given) === null) throw new Error("A clearance is between bodies, occurrences or their names.");
      const home = body && nothing(read(body, "assemblyContext")) ? read(body, "parentComponent") : undefined;
      if (home !== undefined && !home.equals(design.rootComponent)) {
        throw new Error(`${body.name} is not in the assembly but in its component, ${home.name}. Take it from occurrence.bRepBodies.`);
      }
      return given;
    }
    const bodies = standing(), occurrences = placed();
    let found = [...bodies, ...occurrences].filter((thing) => called(thing) === given);
    if (found.length === 0) found = occurrences.filter((o) => read(o, "component", "name") === given);
    if (found.length === 1) return found[0];
    const names = (found.length > 0 ? found : [...occurrences, ...bodies]).map(called), some = names.slice(0, 30).join(", ");
    if (found.length > 0) throw new Error(`'${given}' can be any of ${found.length}: ${some}. Bodies with one name can be told apart in a script: ma.clearance(one, two).`);
    throw new Error(`There is no body or component '${given}'. There are: ${some}${names.length > 30 ? ", ..." : ""}.`);
  }

  // Which of these bodies overlap, two by two, of the pairs that are wanted. To touch is not to overlap.
  // It takes bodies: of an occurrence, Fusion leaves out those whose own light bulb is off.
  function common(bodies, wanted = () => true) {
    const homes = bodies.map((b) => read(b, "parentComponent")), titles = bodies.map((b) => read(b, "name"));
    const analyse = (places) => {
      const input = design.createInterferenceInput(collection(places.map((i) => bodies[i])));
      input.areCoincidentFacesIncluded = false;
      return list(design.analyzeInterference(input));
    };
    const overlaps = [], not_checked = [], asked = new Set();
    const name = (places) => places.map((i) => called(bodies[i]));
    const pairs = (some, others) => some.flatMap((i) => others.filter((j) => i !== j).map((j) => (i < j ? [i, j] : [j, i])));
    const record = (places, found) => {
      const [one, two] = name(places), pair = { one, two };
      try {
        overlaps.push({ ...pair, volume: found.reduce((sum, r) => sum + r.interferenceBody.volume, 0) });
      } catch (e) {
        overlaps.push({ ...pair, volume: null, reason: e.message });
      }
    };
    const both = (places) => {
      const key = places.join();
      if (asked.has(key) || !wanted(...places)) return;
      asked.add(key);
      try {
        const found = analyse(places);
        if (found.length > 0) record(places, found);
      } catch (e) {
        not_checked.push({ bodies: name(places), reason: e.message });
      }
    };
    const all = bodies.map((_, i) => i);
    // A result has the bodies as they are in their own components, and does not say where. Which two it
    // is about is plain if there is one place for each. If not, each two it can be are asked for alone.
    const places = (entity) => {
      const home = read(entity, "parentComponent"), title = read(entity, "name");
      const can = all.filter((i) => titles[i] === title && homes[i].equals(home));
      return can.length > 0 ? can : all; // rather too many questions than an overlap that goes missing
    };
    if (all.length < 3) {
      if (all.length === 2) both(all);
      return { overlaps, not_checked };
    }
    let found;
    try {
      found = analyse(all);
    } catch {
      pairs(all, all).forEach(both); // one pair that cannot be worked out must not cost the others
      return { overlaps, not_checked };
    }
    const plain = new Map();
    for (const r of found) {
      const can = pairs(places(r.entityOne), places(r.entityTwo));
      if (can.length !== 1) can.forEach(both);
      else if (wanted(...can[0])) plain.set(can[0].join(), [...(plain.get(can[0].join()) ?? []), r]);
    }
    plain.forEach((results, key) => record(key.split(",").map(Number), results));
    return { overlaps, not_checked };
  }

  function interference() {
    const all = standing(), solids = all.filter((b) => read(b, "isSolid") !== false);
    const { overlaps, not_checked } = common(solids);
    const others = all.filter((b) => !solids.includes(b)).map((b) => ({ bodies: [called(b)], reason: "It is not a solid." }));
    return { compared: solids.length, overlaps: overlaps.sort((a, b) => b.volume - a.volume), not_checked: [...others, ...not_checked] };
  }

  function clearance(...given) {
    if (given.length !== 2) throw new Error(`A clearance is between two bodies or components, not ${given.length}.`);
    const [one, two] = given.map(part), [a, b] = [one, two].map(within);
    for (const [thing, bodies] of [[one, a], [two, b]]) {
      if (bodies.length === 0) throw new Error(`There is no body in ${called(thing)}.`);
    }
    if (a.some((body) => b.some((other) => body.equals(other)))) throw new Error(`${called(one)} and ${called(two)} are not two different things.`);
    const found = app.measureManager.measureMinimumDistance(one, two);
    const at = [found.positionOne, found.positionTwo].map((p) => [p.x, p.y, p.z]);
    const out = { one: called(one), two: called(two), distance: found.value, at, overlap: false };
    const { overlaps, not_checked } = common([...a, ...b], (i, j) => i < a.length && j >= a.length);
    const unknown = overlaps.find((r) => r.volume === null) ?? not_checked[0];
    if (overlaps.length === 0) return unknown === undefined ? out : { ...out, overlap: null, reason: unknown.reason };
    // Of one that is inside the other, the surfaces can be apart.
    Object.assign(out, { distance: 0, overlap: true });
    if (unknown !== undefined) return { ...out, volume: null, reason: unknown.reason };
    return { ...out, volume: overlaps.reduce((sum, r) => sum + r.volume, 0) };
  }

  return { inspect, measure, threads, construction, interference, clearance, digest, changes, issues };
})()
