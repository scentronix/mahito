// Takes a picture of the design.
({ view = "iso", width = 1280, height = 960, fit = true, out, inline = false }, S) => {
  const VIEWS = {
    iso: "IsoTopRight", front: "Front", back: "Back", left: "Left", right: "Right", top: "Top", bottom: "Bottom",
  };
  const fail = (code, message, hint) => S("fail", code, message, hint);
  if (!["all", "current"].includes(view) && VIEWS[view] === undefined) fail("BAD_PARAMS", `There is no view '${view}'.`, `There are: all, current, ${Object.keys(VIEWS).join(", ")}.`);
  if (![width, height].every((n) => n >= 16 && n <= 8192)) fail("BAD_PARAMS", "A picture is between 16 and 8192 pixels on each side.");

  const viewport = app.activeViewport;
  if (viewport === null) fail("FUSION_ERROR", "Fusion has no view of the design to take a picture of.");

  if (!S("show", view === "all") && view === "all") fail("BAD_PARAMS", "Fusion takes a picture of one view at a time.", "Take front, top, right and iso one after another.");

  const path = S("path", /\.png$/i.test(out) ? out : `${out}.png`), before = viewport.camera;
  if (view !== "current") {
    const camera = viewport.camera;
    camera.isSmoothTransition = false;
    if (view !== "all") camera.viewOrientation = adsk.core.ViewOrientations[`${VIEWS[view]}ViewOrientation`];
    camera.isFitView = fit;
    viewport.camera = camera;
  }
  let file;
  try {
    viewport.refresh();
    file = viewport.saveAsImageFile(path, width, height) ? S("stat", path) : null;
  } finally {
    if (view !== "current") {
      before.isSmoothTransition = false;
      viewport.camera = before; // whoever sits at the screen keeps their own view
    }
  }
  if (file === null) fail("FUSION_ERROR", `${path} was not written.`);
  return { path, view, width, height, bytes: file.bytes, ...(inline ? { image_base64: S("base64", path) } : {}) };
}
