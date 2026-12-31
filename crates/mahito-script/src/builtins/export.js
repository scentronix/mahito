// Writes the design, or one component of it, to a file. As DXF a flat face, a sketch or the flat pattern of sheet
// metal, which there is as STEP too; `find.js` finds the body.
({ out, format, component: wanted, body, sketch, view, flat_pattern: pattern }, S, find) => {
  // What makes each format's options. The mesh formats take the geometry before the file's name.
  const MAKERS = {
    f3d: ["createFusionArchiveExportOptions"], step: ["createSTEPExportOptions"], iges: ["createIGESExportOptions"],
    sat: ["createSATExportOptions"], smt: ["createSMTExportOptions"], usdz: ["createUSDExportOptions"],
    stl: ["createSTLExportOptions", true], "3mf": ["createC3MFExportOptions", true], obj: ["createOBJExportOptions", true],
  };
  const SHORT = { stp: "step", igs: "iges" };
  const fail = (code, message, hint) => S("fail", code, message, hint);

  const ending = /\.([A-Za-z0-9]+)$/.exec(out)?.[1].toLowerCase(), kind = format ?? SHORT[ending] ?? ending;
  // Only Mahito's own modeller writes it.
  const dxf = kind === "dxf", draws = S("dxf");
  if (!dxf && MAKERS[kind] === undefined) {
    fail("BAD_PARAMS", `'${out}' does not say which format to write.`, `Use one of these endings, or give the format: ${[...Object.keys(MAKERS), ...(draws ? ["dxf"] : [])].join(", ")}.`);
  }
  if (pattern && !["dxf", "step"].includes(kind)) fail("BAD_PARAMS", "A flat pattern is written as dxf or step.");
  if (!dxf && !pattern && [body, sketch, view].some((given) => given !== undefined)) {
    fail("BAD_PARAMS", "Only a dxf or a flat pattern is of one body, sketch or view.", "Leave them out, or name the component.");
  }
  if (dxf && !draws) {
    fail("BAD_PARAMS", "Mahito's own modeller writes dxf, and not Fusion.", "`ma pull` reads the design into a document, and `ma export` writes it from there.");
  }
  if (sketch !== undefined && (body !== undefined || view !== undefined || pattern)) {
    fail("BAD_PARAMS", "A sketch is written as it is drawn, without a body, a view or a flat pattern.", "Leave them out.");
  }
  const found = find({ component: wanted, body }, S), component = found.of;
  const path = S("path", ending === undefined ? `${out}.${kind}` : out);

  const solid = () => {
    const manager = design.exportManager, [method, geometryFirst] = MAKERS[kind];
    if (typeof Object.getPrototypeOf(manager)[method] !== "function") {
      fail("NEEDS_FUSION", `Mahito's own modeller does not write ${kind}.`, "`ma push` rebuilds the document in Fusion, and `ma fusion export` writes it from there.");
    }
    const options = geometryFirst ? manager[method](component, path) : manager[method](path, component);
    if ("sendToPrintUtility" in Object.getPrototypeOf(options)) options.sendToPrintUtility = false; // a file, never a print program
    return manager.execute(options) ? { component: component.name } : null;
  };

  // A part is written as it is by itself, wherever its component is placed.
  const drawing = () => {
    if (sketch !== undefined) {
      const drawn = found.parts().flatMap((of) => of.sketches.toArray().map((one) => ({ of, one }))), named = drawn.filter((s) => s.one.name === sketch);
      if (named.length === 0) fail("BAD_PARAMS", `There is no sketch named '${sketch}'${wanted === undefined ? "" : ` in ${wanted}`}.`, drawn.length === 0 ? "There are none." : `There are: ${drawn.slice(0, 30).map((s) => s.one.name).join(", ")}.`);
      if (named.length > 1) fail("BAD_PARAMS", `There is a sketch named '${sketch}' in each of: ${named.map((s) => s.of.name).join(", ")}.`, "Name one of these as the component.");
      return { component: named[0].of.name, sketch, ...S("dxf", path, named[0].one, null) };
    }
    const bodies = found.bodies().reduce((kept, b) => (kept.some((k) => k.name === b.name && k.p.of.equals(b.p.of)) ? kept : [...kept, b]), []);
    if (bodies.length === 0) fail("MODEL_ERROR", "There is no body to export.", pattern ? "A flat pattern is of a body of sheet metal." : "Name the `sketch` that is to be written.");
    if (bodies.length > 1) {
      const names = bodies.slice(0, 30).map((b) => `${b.name} in ${b.p.of.name}`);
      fail("BAD_PARAMS", `A ${pattern ? "flat pattern is of one body" : "dxf is of one flat face"}, and there are ${bodies.length} bodies: ${names.join(", ")}.`, `Name the \`body\`${pattern ? " or the `component` it is in" : ", the `component` it is in, or a `sketch`"}.`);
    }
    const [{ one, name, p }] = bodies;
    const own = one.nativeObject ?? one;
    return { component: p.of.name, body: name, ...S(pattern ? `flat_${kind}` : "dxf", path, own, view ?? null) };
  };

  let done;
  try {
    done = dxf || pattern ? drawing() : solid();
  } catch (e) {
    const failed = ma.issues().filter((f) => f.state === "error").map((f) => `${f.name}: ${f.message}`);
    // With all of it left out there is nothing to write, and that alone does not say why.
    if (failed.length === 0 || !["MODEL_ERROR", "FUSION_ERROR"].includes(e.code)) throw e;
    fail(e.code, e.message, `These features failed. ${failed.slice(0, 5).join(" ")}`);
  }
  const file = S("stat", path);
  if (done === null || file === null) fail("FUSION_ERROR", `${path} was not written.`);
  return { path, format: kind, bytes: file.bytes, ...done, issues: ma.issues() };
}
