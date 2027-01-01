// Reading a design: what `ma inspect` and `ma measure` answer, and the digest an edit's report is
// made from. Works on any host with the API's shape, and on a design in any state: whatever does
// not apply is left out, because one odd object must not cost the whole report.
({ highEnd }) => {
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
  const xyz = (p) => [p.x, p.y, p.z];
  const dot = (a, b) => a.reduce((sum, v, i) => sum + v * b[i], 0), add = (a, b, k) => a.map((v, i) => v + b[i] * k);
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
    const inside = (c, one) => (c.equals(design.rootComponent) ? "" : `${read(c, "name")}/`) + read(one, "name");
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
          for (const f of list(read(c, "features", kind))) out.expressions[`${inside(c, f)}.suppressedElementsIds`] = String(read(f, "suppressedElementsIds") ?? "") || "none";
        }
        const rule = read(c, "activeSheetMetalRule");
        if (rule === undefined) continue;
        const of = `${c.name}.activeSheetMetalRule`;
        out.expressions[of] = read(rule, "name");
        ruled(of, rule);
      }
      // Without sheet metal there is a list of them, and counting it fails.
      const rules = read(design, "designSheetMetalRules");
      for (const rule of read(rules, "count") ? list(rules) : []) if (!read(rule, "isUsed")) ruled(`the rule ${read(rule, "name")}`, rule);
    }
    // The one from before comes back as JSON, which has no `undefined`.
    out.densities = Object.fromEntries(list(read(design, "materials")).map((m) => [read(m, "name"), kgPerM3(m) ?? null]));
    if (out.bodies <= 1000) {
      out.made_of = {};
      for (const c of all) {
        for (const b of list(read(c, "bRepBodies"))) {
          const name = inside(c, b);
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
    const info = read(t, "threadInfo"), hole = read(t, "hole", "name"), face = list(read(t, "faces"))[0];
    const out = {
      name: read(t, "name"), component: read(c, "name"), ...(hole === undefined ? {} : { hole }),
      type: read(info, "threadType"), designation: read(info, "threadDesignation"), class: read(info, "threadClass"),
      inside: read(info, "isInternal"), diameter: round(read(info, read(info, "isInternal") ? "minorDiameter" : "majorDiameter")), hand: read(info, "isRightHanded") === false ? "left" : "right", full_length: read(t, "isFullLength"),
    };
    if (read(t, "isSuppressed") || read(t, "hole", "isSuppressed")) out.suppressed = true;
    if (out.full_length) return out;
    out.length = round(read(t, "threadLength", "value")); out.offset = round(read(t, "threadOffset", "value"));
    // The way out of the end it starts at. A hole's is always at the top.
    if (hole === undefined && face !== undefined) out.from = highEnd(face).map((v) => round(read(t, "threadLocation") === 1 ? -v : v) + 0);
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
        const g = read(item, "geometry"), tidy = (a) => a.map((v) => round(v) + 0);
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
      if (kind === "EllipticalCylinder") return { at, along, across: xyz(g.majorAxis), sizes: [g.majorRadius, g.minorRadius] };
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

  const cross = (a, b) => [0, 1, 2].map((i) => a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3]);
  const sized = (a, size) => a.map((v) => (v / Math.hypot(...a)) * size);
  // Some points of a face that show how far it is from an axis: a few of every edge, and one within.
  const spots = (f) => [f.pointOnFace, ...list(f.edges).flatMap((e) => [read(e, "startVertex", "geometry"), read(e, "endVertex", "geometry"), e.pointOnEdge])]
    .filter((p) => !nothing(p)).map(xyz);
  const SAME = 1e-4; // a micrometre
  // Where on an axis a point is, and how far from it.
  const seen = ({ at, along }, p) => {
    const off = add(p, at, -1), z = dot(off, along);
    return { z, far: Math.hypot(...add(off, along, -z)) };
  };
  // A way square to another, of this size.
  const square = (along, size) => sized(cross(along, Math.abs(along[0]) < 0.6 ? [1, 0, 0] : [0, 1, 0]), size);

  const isCylinder = (f) => f.geometry.surfaceType === C.SurfaceTypes.CylinderSurfaceType;
  const hollow = (f) => {
    const g = f.geometry, normal = xyz(f.evaluator.getNormalAtPoint(f.pointOnFace)[1]);
    return dot(normal, add(xyz(f.pointOnFace), xyz(g.origin), -1)) < 0;
  };
  // From where to where along an axis some faces go. An edge that is not flat goes furthest anywhere.
  const reach = (faces, axis) => {
    const ends = faces.map((f) => {
      const box = app.measureManager.getOrientedBoundingBox(f, ...[axis.along, square(axis.along, 1)].map((v) => C.Vector3D.create(...v)));
      const { z } = seen(axis, xyz(box.centerPoint));
      return [z - box.length / 2, z + box.length / 2];
    });
    return [Math.min(...ends.map(([low]) => low)), Math.max(...ends.map(([, high]) => high))];
  };
  const inLine = (axis, at, along) => [0, 1].every((z) => seen(axis, add(at, along, z)).far < SAME);
  const about = (f, axis, radius) => isCylinder(f) && Math.abs(f.geometry.radius - radius) < 2e-6 && inLine(axis, xyz(f.geometry.origin), xyz(f.geometry.axis));

  const named = (f) => {
    const own = read(f, "nativeObject") ?? f, body = read(own, "body");
    return [read(body, "parentComponent", "id"), read(body, "name"), read(own, "tempId")].join();
  };
  // Where in the timeline something is. What is in a closed group has the place of that.
  const LAST = Number.MAX_VALUE; // when that cannot be told
  const step = (o) => { const at = read(o, "index") ?? -1; return at < 0 ? read(o, "parentGroup", "index") ?? LAST : at; };
  const onlyTakes = (f) => [F.FeatureOperations.CutFeatureOperation, F.FeatureOperations.IntersectFeatureOperation].includes(read(f, "operation"))
    || /(Hole|Chamfer|Fillet|Thread)Feature$/.test(read(f, "objectType"));

  // Whether the face of a thread may not be what it was put on, by the faces that something later made at its ends. A
  // thread of a length begins at one: that has to be the old one. Any other only has to have grown no longer.
  function remade(t, faces, axis, copy, known) {
    known.makers ??= components().flatMap((c) => list(read(c, "features"))).map((f) => ({ f, at: step(read(f, "timelineObject")) }));
    const after = t.at === LAST ? 0 : t.at, own = faces.map(named), whole = t.long === undefined;
    const [low, high] = reach(faces, axis), ends = whole ? [low, high] : [t.high ? high : low];
    const there = faces.flatMap((f) => list(f.edges)).filter((e) => { const [a, b] = reach([e], axis); return ends.some((z) => z > a - SAME && z < b + SAME); })
      .flatMap((e) => list(e.faces)).map(named).filter((name) => !own.includes(name));
    return known.makers.some((it) => {
      if (it.at < after || t.of.some((f) => f.equals(it.f)) || (whole && onlyTakes(it.f))) return false;
      it.faces ??= new Set(list(read(it.f, "faces")).map(named));
      const has = (name) => it.faces.has(name);
      return copy ? there.some(has) && !own.some(has) : there.some(has) || (whole && own.some(has));
    });
  }

  // Where the threads of a component are in Fusion, which tells the faces each is on. Of those that a pattern or mirror
  // made it does not tell what they are copies of. Where a thread is unsure, it goes from and to no end.
  function placesInFusion(component, all, own, known) {
    const made = ["rectangularPatternFeatures", "circularPatternFeatures", "mirrorFeatures"].flatMap((kind) => list(read(component, "features", kind)))
      .flatMap((f) => list(read(f, "faces")).filter(isCylinder).map((face) => ({ face, at: step(read(f, "timelineObject")), mirror: /Mirror/.test(read(f, "objectType")) })));
    const axis = (f) => ({ at: xyz(f.geometry.origin), along: xyz(f.geometry.axis) });
    const since = new Map(made.map((it) => [named(it.face), it.at]));
    const live = all.flatMap((t, i) => {
      const hole = read(t, "hole"), wide = read(hole, "countersinkDiameter", "value");
      if (read(t, "isSuppressed") || read(hole, "isSuppressed")) return [];
      const long = read(t, "isFullLength") ? undefined : read(t, "threadLength", "value"), offset = read(t, "threadOffset", "value");
      // That of a hole is measured from the top, and its cylinder begins below what is wider there.
      const above = read(hole, "counterboreDepth", "value") ?? (wide === undefined ? 0 : (wide - hole.holeDiameter.value) / 2 / Math.tan(hole.countersinkAngle.value / 2));
      const at = step(read(t, "timelineObject") ?? read(hole, "timelineObject"));
      const it = {
        ...own[i], of: [t, hole].filter((f) => f !== undefined), at, faces: list(read(t, "faces")).filter((f) => isCylinder(f) && !(since.get(named(f)) > at)),
        long, offset, start: long === undefined ? undefined : offset - above, high: read(t, "threadLocation") === 0, top: read(hole, "position"),
      };
      // What is cut out of it later leaves more faces than one.
      const places = it.faces.map((f) => [axis(f), it.faces.filter((other) => about(other, axis(f), it.radius))]);
      return [{ ...it, places, sure: places.length > 0 && places.every(([axis, faces]) => !remade(it, faces, axis, false, known)) }];
    }).sort((a, b) => Math.sign(a.at - b.at));
    const like = (f, t) => Math.abs(f.geometry.radius - t.radius) < 2e-6 && hollow(f) === t.inside;
    const marked = new Set([...live.flatMap((t) => t.faces), ...made.map((it) => it.face)].map(named));
    const plain = made.length === 0 ? [] : list(component.bRepBodies).flatMap((b) => list(b.faces)).filter((f) => isCylinder(f) && !marked.has(named(f)));
    const place = (t, axis, faces, copy, sure) => {
      const { name, kind, pitch, inside, radius } = t, [low, high] = reach(faces, axis);
      const it = { name, kind, pitch, inside, radius, ...axis, faces: faces.map(named) };
      let from = low, to = high;
      if (t.long !== undefined && !copy && t.top !== undefined) {
        const z = seen(axis, xyz(t.top)).z, way = low + high > 2 * z ? 1 : -1;
        [from, to] = [t.offset, t.offset + t.long].map((down) => z + way * down).sort((a, b) => a - b);
      } else if (!sure) return { ...it, from: -Infinity, to: Infinity };
      else if (t.long !== undefined) {
        from = t.high ? high - t.start - t.long : low + t.start;
        to = from + t.long;
      }
      return { ...it, from: Math.max(from, low), to: Math.min(to, high) };
    };
    return live.flatMap((t, i) => {
      // One that can be a copy of what differs is of none: rather an overlap too many than one that goes missing.
      const copies = made.filter(({ face, at, mirror }) => {
        const all = live.filter((u) => like(face, u)), as = (u) => ["kind", "long", "start", "high"].every((key) => u[key] === t[key]);
        return all[0] === live[i] && all.every((u) => as(u) && u.sure && at > u.at) && !(mirror && t.long !== undefined) && !plain.some((f) => like(f, t));
      });
      return [
        ...t.places.map(([axis, faces]) => place(t, axis, faces, false, t.sure)),
        ...copies.map(({ face }) => place(t, axis(face), [face], true, !remade(t, [face], axis(face), true, known))),
      ];
    });
  }

  // The threads of a component and their copies: the axis, the radius, and from where to where along the axis.
  function threadPlaces(component, known) {
    const all = list(read(component, "features", "threadFeatures")), own = all.map((t) => {
      const info = read(t, "threadInfo"), inside = read(info, "isInternal");
      return {
        name: read(info, "threadDesignation"), kind: [read(info, "threadType"), read(info, "threadDesignation"), read(t, "isRightHanded")].join(),
        pitch: read(info, "threadPitch"), inside, radius: read(info, inside ? "minorDiameter" : "majorDiameter") / 2,
      };
    });
    const told = all.length > 0 ? H.service("threads", component) : [];
    const wound = told === null ? placesInFusion(component, all, own, known) : told.map(({ nth, ...place }) => ({ ...own[nth], ...place }));
    // Where another was made later on the same cylinder, a thread ends.
    return wound.flatMap((t, i) => wound.slice(i + 1).reduce((left, u) => {
      if (u.kind === t.kind || u.inside !== t.inside || Math.abs(u.radius - t.radius) > 2e-6 || !inLine(t, u.at, u.along)) return left;
      const { z } = seen(t, u.at), way = Math.sign(dot(u.along, t.along)), [low, high] = [u.from, u.to].map((at) => z + way * at).sort((a, b) => a - b);
      return left.flatMap((it) => [{ ...it, to: Math.min(it.to, low) }, { ...it, from: Math.max(it.from, high) }]).filter((it) => it.to - it.from > SAME);
    }, [t])).filter((t) => Number.isFinite(t.to - t.from));
  }

  // Those of a body where it stands.
  function threaded(body, known) {
    const home = read(body, "parentComponent"), id = read(home, "id");
    if (!known.threads.has(id)) known.threads.set(id, threadPlaces(home, known));
    const m = read(body, "assemblyContext", "transform2")?.asArray() ?? [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];
    const put = (p, one) => [0, 4, 8].map((row) => dot(p, m.slice(row, row + 3)) + one * m[row + 3]);
    const faces = known.threads.get(id).length > 0 ? list(body.faces).filter(isCylinder) : [];
    return known.threads.get(id).map((t) => ({ ...t, at: put(t.at, 1), along: put(t.along, 0) })).filter((t) => faces.some((f) => {
      if (!about(f, t, t.radius) || hollow(f) !== t.inside || t.faces?.includes(named(f)) === false) return false;
      const [low, high] = reach([f], t);
      return Math.min(high, t.to) - Math.max(low, t.from) > SAME;
    }));
  }

  // The threads that two bodies are screwed together by, if those are all that they have in common. A thread is a
  // smooth cylinder here, so what they have in common is a tube, as thick as the thread is deep.
  function screwed(one, two, bodies, known) {
    const [some, others] = [one, two].map((body) => threaded(body, known)), held = [];
    for (const a of some) {
      for (const b of others) {
        if (a.kind !== b.kind || a.inside === b.inside) continue;
        const ends = [b.from, b.to].map((z) => seen(a, add(b.at, b.along, z)));
        if (ends.some((p) => p.far > SAME)) continue;
        const from = Math.max(a.from, Math.min(...ends.map((p) => p.z))), to = Math.min(a.to, Math.max(...ends.map((p) => p.z)));
        if (to - from < SAME) continue;
        const [thin, wide] = [a.radius, b.radius].sort((p, q) => p - q);
        held.push({ ...a, thin, wide, from, to, nut: a.inside ? one : two });
      }
    }
    if (held.length === 0) return [];
    const point = (h, z, turn = [0, 0, 0]) => C.Point3D.create(...add(add(h.at, h.along, z), turn, 1));
    const solid = (body, p) => body.pointContainment(p) === F.PointContainment.PointInsidePointContainment;
    for (const h of held) {
      // The chamfer that a thread begins with is less than a turn of it. At the bottom of a hole there is none.
      const [low, high] = reach(list(h.nut.faces).filter((f) => about(f, h, h.thin)), h);
      const u = square(h.along, h.thin - 1e-3), w = cross(h.along, u);
      const shut = (z) => [u, w, u.map((v) => -v), w.map((v) => -v)].some((turn) => solid(h.nut, point(h, z, turn)));
      h.low = shut(low - 2e-3) ? Math.max(low, h.from - h.pitch) : h.from - h.pitch;
      h.high = shut(high + 2e-3) ? Math.min(high, h.to + h.pitch) : h.to + h.pitch;
    }
    const used = new Map();
    for (const body of bodies) {
      for (const f of list(body.faces)) {
        const h = held.find((h) => {
          if (!spots(f).map((p) => seen(h, p)).every(({ far }) => far > h.thin - SAME && far < h.wide + SAME)) return false;
          const [low, high] = reach([f], h);
          return low > h.low - SAME && high < h.high + SAME;
        });
        if (h === undefined) return [];
        used.set(h, [...(used.get(h) ?? []), f]);
      }
      // A screw that goes through the bottom of its hole has the middle in common with it as well.
      for (const h of used.keys()) {
        const zs = list(body.faces).flatMap(spots).map((p) => seen(h, p).z).sort((a, b) => a - b);
        const middles = zs.slice(1).map((z, i) => [zs[i], z]).filter(([a, b]) => b - a > 1e-6).map(([a, b]) => (a + b) / 2);
        if (middles.some((z) => solid(body, point(h, z)))) return [];
      }
    }
    return [...used].map(([h, faces]) => {
      const [[a, b], [c, d]] = [h.thin, h.wide].map((radius) => reach(faces.filter((f) => about(f, h, radius)), h));
      return { thread: h.name, length: round(Math.min(b, d, h.to) - Math.max(a, c, h.from)) };
    });
  }

  // Which of these bodies overlap, two by two, of the pairs that are wanted. To touch is not to overlap.
  // It takes bodies: of an occurrence, Fusion leaves out those whose own light bulb is off.
  // Two that are `joined` by something are no overlap.
  function common(bodies, wanted = () => true, joined = () => []) {
    const known = { threads: new Map() };
    const homes = bodies.map((b) => read(b, "parentComponent")), titles = bodies.map((b) => read(b, "name"));
    const analyse = (places) => {
      const input = design.createInterferenceInput(collection(places.map((i) => bodies[i])));
      input.areCoincidentFacesIncluded = false;
      return list(design.analyzeInterference(input));
    };
    const overlaps = [], joints = [], not_checked = [], asked = new Set();
    const name = (places) => places.map((i) => called(bodies[i]));
    const pairs = (some, others) => some.flatMap((i) => others.filter((j) => i !== j).map((j) => (i < j ? [i, j] : [j, i])));
    const record = (places, found) => {
      const [one, two] = name(places), pair = { one, two };
      const parts = () => found.map((r) => r.interferenceBody);
      try {
        const by = joined(...places.map((i) => bodies[i]), parts(), known);
        if (by.length > 0) return void joints.push(...by.map((thread) => ({ ...pair, ...thread })));
      } catch {} // what cannot be told of its threads is an overlap
      try {
        overlaps.push({ ...pair, volume: parts().reduce((sum, b) => sum + b.volume, 0) });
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
      return { overlaps, joints, not_checked };
    }
    let found;
    try {
      found = analyse(all);
    } catch {
      pairs(all, all).forEach(both); // one pair that cannot be worked out must not cost the others
      return { overlaps, joints, not_checked };
    }
    const plain = new Map();
    for (const r of found) {
      const can = pairs(places(r.entityOne), places(r.entityTwo));
      if (can.length !== 1) can.forEach(both);
      else if (wanted(...can[0])) plain.set(can[0].join(), [...(plain.get(can[0].join()) ?? []), r]);
    }
    plain.forEach((results, key) => record(key.split(",").map(Number), results));
    return { overlaps, joints, not_checked };
  }

  function interference() {
    const all = standing(), solids = all.filter((b) => read(b, "isSolid") !== false);
    const { overlaps, joints: threads, not_checked } = common(solids, undefined, screwed);
    const others = all.filter((b) => !solids.includes(b)).map((b) => ({ bodies: [called(b)], reason: "It is not a solid." }));
    return { compared: solids.length, overlaps: overlaps.sort((a, b) => b.volume - a.volume), threads, not_checked: [...others, ...not_checked] };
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
}
