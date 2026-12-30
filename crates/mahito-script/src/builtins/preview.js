// Takes a picture of the design. `cam`'s part `toolpaths` comes with it if they are to be in it.
({ view = "iso", component, body, setup, operation, width = 1280, height = 960, fit = true, out, inline = false }, S, findToolpaths) => {
  const VIEWS = {
    iso: "IsoTopRight", front: "Front", back: "Back", left: "Left", right: "Right", top: "Top", bottom: "Bottom",
  };
  const fail = (code, message, hint) => S("fail", code, message, hint);
  if (!["all", "current"].includes(view) && VIEWS[view] === undefined) fail("BAD_PARAMS", `There is no view '${view}'.`, `There are: all, current, ${Object.keys(VIEWS).join(", ")}.`);
  if (![width, height].every((n) => n >= 16 && n <= 8192)) fail("BAD_PARAMS", "A picture is between 16 and 8192 pixels on each side.");

  if (findToolpaths === undefined && (setup !== undefined || operation !== undefined)) {
    fail("NEEDS_FUSION", "Only Fusion has toolpaths to take a picture of.", "`ma push` rebuilds the document in Fusion, and `ma fusion preview` takes the picture there; see `ma guide cam`.");
  }
  if (findToolpaths !== undefined && (component !== undefined || body !== undefined)) {
    fail("BAD_PARAMS", "Toolpaths are shown on the whole part, not on one component or body.", "Leave the component and the body out, or take a picture of them without a setup or an operation.");
  }

  // What is to be shown alone. A component is seen where it is placed: of several places, the first.
  const find = () => {
    if (design === null) fail("NO_DESIGN", `${doc.name} has no design to take a picture of.`);
    const root = design.rootComponent;
    const places = [{ at: root, of: root }, ...root.allOccurrences.toArray().map((at) => ({ at, of: at.component }))];
    const known = (names) => (names.length === 0 ? "There are none." : `There are: ${[...new Set(names)].slice(0, 30).join(", ")}.`);
    // Two components can have one name, so it does not tell whether two places are of the same.
    const components = (list) => list.reduce((kept, p) => (kept.some((k) => k.of.equals(p.of)) ? kept : [...kept, p]), []);
    const RENAME = "Nothing else tells components of one name apart here: give one another name first, with component.name in a script.";

    const called = component === undefined ? [places[0]] : components(places.filter((p) => p.of.name === component));
    if (called.length === 0) fail("BAD_PARAMS", `There is no component named '${component}'.`, known(places.map((p) => p.of.name)));
    if (called.length > 1) {
      const where = called.map((p) => (p.at === root ? "the design itself" : p.at.fullPathName));
      fail("BAD_PARAMS", `There are ${called.length} components named '${component}': ${where.join(", ")}.`, RENAME);
    }
    const [place] = called;
    if (body === undefined) return { ...place, shown: [place.at] };

    const inside = place.at === root ? places
      : [place, ...places.slice(1).filter((p) => p.at.fullPathName.startsWith(`${place.at.fullPathName}+`))];
    const bodies = inside.flatMap((p) => p.at.bRepBodies.toArray().map((one) => ({ p, one, name: one.name })));
    const named = bodies.filter((b) => b.name === body);
    if (named.length === 0) fail("BAD_PARAMS", `There is no body named '${body}'${component === undefined ? "" : ` in ${component}`}.`, known(bodies.map((b) => b.name)));
    const homes = components(named.map((b) => b.p)).map((p) => p.of.name);
    if (homes.length > 1 && (component === undefined || named[0].p !== place)) {
      const ways = homes.filter((name) => homes.indexOf(name) === homes.lastIndexOf(name));
      const hint = [ways.length > 0 ? `Name one of these as the component: ${ways.join(", ")}.` : "", ways.length < homes.length ? RENAME : ""];
      fail("BAD_PARAMS", `There is a body named '${body}' in each of: ${homes.join(", ")}.`, hint.join(" ").trim());
    }
    return { ...named[0].p, shown: named.filter((b) => b.p === named[0].p).map((b) => b.one) };
  };

  // Fusion draws what can be seen on the screen. This runs as a probe there, so Fusion puts it all back.
  const hide = ({ at, of }) => {
    const root = design.rootComponent, whole = of.equals(root);
    if (whole) {
      // Someone may have isolated a part, which hides all that is asked for here.
      for (const o of root.allOccurrences) if (o.isIsolated) o.isIsolated = false;
    } else {
      for (let o = at; o !== null; o = o.assemblyContext) o.isLightBulbOn = true;
      at.isIsolated = true;
    }
    if (body === undefined) return;
    for (const b of of.bRepBodies) b.isLightBulbOn = b.name === body;
    for (const o of whole ? root.occurrences : at.childOccurrences) o.isLightBulbOn = false;
    of.isBodiesFolderLightBulbOn = true;
    of.isSketchFolderLightBulbOn = false;
  };

  const alone = component === undefined && body === undefined ? null : find();
  if (!S("show", view === "all", alone?.shown ?? null)) {
    if (view === "all") fail("BAD_PARAMS", "Fusion takes a picture of one view at a time.", "Take front, top, right and iso one after another.");
    if (alone !== null) hide(alone);
  }

  const toolpaths = findToolpaths?.({ setup, operation }, S);
  const path = S("path", /\.png$/i.test(out) ? out : `${out}.png`);
  let file, viewport = null, before;
  try {
    toolpaths?.show();
    viewport = app.activeViewport; // each workspace has its own, so not before that
    if (viewport === null) fail("FUSION_ERROR", "Fusion has no view of the design to take a picture of.");
    before = viewport.camera;
    if (view !== "current") {
      const camera = viewport.camera;
      camera.isSmoothTransition = false;
      if (view !== "all") camera.viewOrientation = adsk.core.ViewOrientations[`${VIEWS[view]}ViewOrientation`];
      camera.isFitView = fit;
      viewport.camera = camera;
    }
    viewport.refresh();
    file = viewport.saveAsImageFile(path, width, height) ? S("stat", path) : null;
  } finally {
    try {
      if (before !== undefined && (view !== "current" || toolpaths !== undefined)) {
        before.isSmoothTransition = false;
        viewport.camera = before; // whoever sits at the screen keeps their own view
      }
    } finally {
      toolpaths?.hide();
    }
  }
  if (file === null) fail("FUSION_ERROR", `${path} was not written.`);
  return { path, view, ...toolpaths?.shown, width, height, bytes: file.bytes, issues: ma.issues(), ...(inline ? { image_base64: S("base64", path) } : {}) };
}
