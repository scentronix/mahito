// Writes the design, or one component of it, to a file.
({ out, format, component: wanted }, S) => {
  // What makes each format's options. The mesh formats take the geometry before the file's name.
  const MAKERS = {
    f3d: ["createFusionArchiveExportOptions"], step: ["createSTEPExportOptions"], iges: ["createIGESExportOptions"],
    sat: ["createSATExportOptions"], smt: ["createSMTExportOptions"], usdz: ["createUSDExportOptions"],
    stl: ["createSTLExportOptions", true], "3mf": ["createC3MFExportOptions", true], obj: ["createOBJExportOptions", true],
  };
  const SHORT = { stp: "step", igs: "iges" };
  const fail = (code, message, hint) => S("fail", code, message, hint);
  if (design === null) fail("NO_DESIGN", `${doc.name} has no design to export.`);

  const ending = /\.([A-Za-z0-9]+)$/.exec(out)?.[1].toLowerCase(), kind = format ?? SHORT[ending] ?? ending;
  if (MAKERS[kind] === undefined) {
    fail("BAD_PARAMS", `'${out}' does not say which format to write.`, `Use one of these endings, or give the format: ${Object.keys(MAKERS).join(", ")}.`);
  }
  const all = design.allComponents.toArray(), component = wanted ? all.find((c) => c.name === wanted) : design.rootComponent;
  if (component === undefined) {
    fail("BAD_PARAMS", `There is no component named '${wanted}'.`, `There are: ${all.slice(0, 30).map((c) => c.name).join(", ")}.`);
  }
  const manager = design.exportManager, [method, geometryFirst] = MAKERS[kind];
  if (typeof Object.getPrototypeOf(manager)[method] !== "function") {
    fail("NEEDS_FUSION", `Mahito's own modeller does not write ${kind}.`, "`ma push` rebuilds the document in Fusion, and `ma fusion export` writes it from there.");
  }
  const path = S("path", ending === undefined ? `${out}.${kind}` : out);
  const options = geometryFirst ? manager[method](component, path) : manager[method](path, component);
  if ("sendToPrintUtility" in Object.getPrototypeOf(options)) options.sendToPrintUtility = false; // a file, never a print program
  let done;
  try {
    done = manager.execute(options);
  } catch (e) {
    const failed = ma.issues().filter((f) => f.state === "error").map((f) => `${f.name}: ${f.message}`);
    // With all of it left out there is nothing to write, and that alone does not say why.
    if (failed.length === 0 || !["MODEL_ERROR", "FUSION_ERROR"].includes(e.code)) throw e;
    fail(e.code, e.message, `These features failed. ${failed.slice(0, 5).join(" ")}`);
  }
  const file = S("stat", path);
  if (!done || file === null) fail("FUSION_ERROR", `${path} was not written.`);
  return { path, format: kind, bytes: file.bytes, component: component.name, issues: ma.issues() };
}
