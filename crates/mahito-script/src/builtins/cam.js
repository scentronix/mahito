// Manufacturing: what a script cannot do for itself. `what` says which part is wanted.
(what) => (params, S) => {
  const fail = (code, message, hint) => S("fail", code, message, hint);
  const list = (c) => (c === null || c === undefined ? [] : Array.isArray(c) ? c : c.toArray());
  const round = (v, digits) => Number(v.toFixed(digits));
  const quoted = (items) => items.slice(0, 30).map((i) => `'${i.name}'`).join(", ");
  const valid = (o) => o.hasToolpath && o.isToolpathValid;
  const need = () => cam ?? fail("NO_CAM", `${doc.name} has no manufacturing data yet.`, "Run `ma fusion cam enable` once for this document.");

  const pick = (items, name, kind) => items.find((i) => i.name === name)
    ?? fail("BAD_PARAMS", `There is no ${kind} named '${name}'.`, items.length > 0 ? `There are: ${quoted(items)}.` : `The document has no ${kind}s.`);
  const theSetup = (name) => {
    const setups = list(need().setups);
    if (name) return pick(setups, name, "setup");
    if (setups.length === 1) return setups[0];
    return setups.length === 0
      ? fail("BAD_PARAMS", "The document has no setups.", "A script makes one with cam.setups; see `ma guide cam`.")
      : fail("BAD_PARAMS", "The document has several setups: name one.", `There are: ${quoted(setups)}.`);
  };

  // --- the library of post processors --------------------------------------------------------------

  const library = () => {
    const posts = adsk.cam.CAMManager.get().libraryManager.postLibrary, places = adsk.cam.LibraryLocations;
    return [["local", places.LocalLibraryLocation], ["fusion", places.Fusion360LibraryLocation]].flatMap(([place, location]) => {
      try {
        return list(posts.createQuery(location).execute())
          .map((post) => ({ post, place, name: post.description, vendor: post.vendor }));
      } catch {
        return []; // a library this account does not have
      }
    });
  };
  const entry = ({ post, place, name, vendor }) => {
    const kinds = Object.getPrototypeOf(adsk.cam.PostCapabilities), flags = post.capability;
    const does = Object.getOwnPropertyNames(kinds).filter((k) => typeof kinds[k] === "number" && !k.startsWith("$") && kinds[k] & flags);
    return { name, vendor, extension: post.extension, library: place, for: does.map((k) => k.toLowerCase()) };
  };
  // The posts whose name or vendor has every word, the closest names first.
  const search = (all, text) => {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean), whole = words.join(" ");
    const rank = ({ name }) => (name.toLowerCase() === whole ? 0 : name.toLowerCase().startsWith(whole) ? 1 : 2);
    return all.filter(({ name, vendor }) => words.every((w) => `${name} ${vendor}`.toLowerCase().includes(w)))
      .sort((a, b) => rank(a) - rank(b) || (a.name.toLowerCase() < b.name.toLowerCase() ? -1 : 1));
  };

  const PARTS = {
    enable() {
      if (cam !== null) return { enabled: true, created: false };
      const manufacture = ui.workspaces.itemById("CAMEnvironment"), before = ui.activeWorkspace;
      if (manufacture === null) fail("FUSION_ERROR", "This Fusion has no Manufacture workspace.");
      manufacture.activate();
      if (before !== null && before.id !== "CAMEnvironment") before.activate(); // the person was somewhere: put them back
      doc.products.itemByProductType("CAMProductType"); // throws if that did not make the data
      return { enabled: true, created: true };
    },

    generate({ setup, operation, all = false, timeout_ms = 600000 }) {
      let covered = list(setup ? theSetup(setup).allOperations : need().allOperations);
      if (operation) covered = [pick(covered, operation, "operation")];
      covered = covered.filter((o) => !o.isSuppressed);
      const wanted = covered.filter((o) => all || !valid(o)), started = S("clock");
      if (wanted.length > 0) {
        const future = cam.generateToolpath(collection(wanted));
        // Toolpaths compute on threads of Fusion's own and land through its event loop, which only
        // turns while this waits if this turns it. The future alone is not the end: it reports done
        // while later operations are still pending, with the toolpaths they had.
        while (!future.isGenerationCompleted || wanted.some((o) => o.isGenerating)) {
          if (S("clock") - started > timeout_ms) {
            fail("LIMIT", `The toolpaths were still computing after ${Math.round(timeout_ms / 1000)} s.`,
              "They go on computing in Fusion: `ma fusion inspect cam` shows where they stand, and `ma fusion cam generate` again waits for the rest.");
          }
          S("pump");
        }
      }
      // The names tell them apart: Fusion gives no two operations of a document the same one.
      const states = new Map(ma.inspect({ what: ["cam"], limit: 10000 }).cam.setups.items.flatMap((s) => s.operations.items).map((o) => [`${o.setup}/${o.name}`, o]));
      const operations = covered.map((o) => {
        const out = { ...states.get(`${o.parentSetup.name}/${o.name}`) };
        try {
          // Feed scale in percent, rapid feed in cm/min and seconds per tool change: Fusion's own defaults.
          const time = valid(o) && cam.getMachiningTime(o, 100, 500, 15);
          if (time) out.machining = { seconds: round(time.machiningTime, 1), feed_cm: round(time.feedDistance, 3), rapid_cm: round(time.rapidDistance, 3), tool_changes: time.toolChangeCount };
        } catch { /* nothing to time */ }
        return out;
      });
      return {
        computed: wanted.length, already_valid: covered.length - wanted.length,
        problems: covered.filter((o, i) => !valid(o) || operations[i].error).length, operations,
      };
    },

    // What a picture of toolpaths has in it, and how they get on the screen and off it. Fusion draws
    // those of the operations that are selected, and only in the Manufacture workspace. A setup that
    // is selected shows none, so its operations are.
    toolpaths({ setup: within, operation: name }) {
      const setup = within === undefined ? undefined : theSetup(within);
      let asked = list((setup ?? need()).allOperations);
      if (setup !== undefined && asked.length === 0) {
        fail("BAD_PARAMS", `The setup '${setup.name}' has no operations.`, "A script adds them with setup.operations; see `ma guide cam`.");
      }
      if (name !== undefined) asked = [pick(asked, name, "operation")];

      // The words are those of `inspect`.
      const state = (o) => (o.isSuppressed ? "suppressed" : valid(o) ? "valid" : o.hasToolpath ? "out of date" : "no toolpath");
      const all = asked.map((operation) => ({ operation, name: operation.name, toolpath: state(operation) }));
      const good = all.filter((o) => o.toolpath === "valid");
      const left = all.filter((o) => o.toolpath !== "valid").map(({ name, toolpath }) => ({ name, toolpath }));
      if (good.length === 0) {
        const typed = (text) => `"${text.replace(/["\\$`]/g, (c) => `\\${c}`)}"`;
        const which = [setup === undefined ? "" : ` --setup ${typed(setup.name)}`, name === undefined ? "" : ` --operation ${typed(name)}`].join("");
        fail("NO_TOOLPATH", `There is no valid toolpath to show: ${left.slice(0, 30).map((o) => `'${o.name}' (${o.toolpath})`).join(", ")}.`,
          left.every((o) => o.toolpath === "suppressed") ? "A suppressed operation has none. A script can set its isSuppressed to false." : `Run \`ma fusion cam generate${which}\`.`);
      }

      const before = ui.activeWorkspace, away = before?.id !== "CAMEnvironment";
      return {
        shown: { setup: (setup ?? asked[0].parentSetup).name, operations: good.map((o) => o.name), ...(left.length > 0 ? { left_out: left } : {}) },
        show() {
          if (away) ui.workspaces.itemById("CAMEnvironment").activate();
          ui.activeSelections.clear();
          // In another workspace Fusion takes the selection too, and shows nothing of it.
          if (ui.activeWorkspace.id !== "CAMEnvironment" || !good.every((o) => ui.activeSelections.add(o.operation))) {
            fail("FUSION_ERROR", "Fusion did not show the toolpaths.");
          }
        },
        // What the person had selected is put back by the add-in, once the command is over.
        hide() {
          try {
            ui.activeSelections.clear();
          } finally {
            if (away) before?.activate();
          }
        },
      };
    },

    posts({ query = "", limit = 40 }) {
      const found = search(library(), query);
      return { count: found.length, posts: found.slice(0, limit).map(entry), ...(found.length > limit ? { truncated: `showing ${limit} of ${found.length}; add a word or raise limit` } : {}) };
    },

    post({ post: wanted, setup: name, name: program = "1001", out = "nc" }) {
      const setup = theSetup(name), operations = list(setup.allOperations).filter((o) => !o.isSuppressed);
      if (operations.length === 0) fail("BAD_PARAMS", `The setup '${setup.name}' has no operations to post.`);
      const stale = operations.filter((o) => !valid(o));
      if (stale.length > 0) {
        fail("NO_TOOLPATH", `${stale.length} of the ${operations.length} operations in '${setup.name}' have no valid toolpath: ${quoted(stale)}.`,
          "Run `ma fusion cam generate` and read what it reports for them.");
      }
      if (!/^[^/\\:]+$/.test(program) || /^\.+$/.test(program)) fail("BAD_PARAMS", `'${program}' is not a program name.`, "Give a name or a number; the folder is `out`.");
      const all = library(), close = search(all, wanted);
      const chosen = all.find((p) => p.name.toLowerCase() === wanted.toLowerCase()) ?? (close.length === 1 ? close[0] : undefined);
      if (chosen === undefined) {
        fail("BAD_PARAMS", close.length === 0 ? `There is no post processor named '${wanted}'.` : `${close.length} post processors match '${wanted}': use a full name.`,
          close.length === 0 ? "`ma fusion cam posts <word>` searches them by control or machine maker." : `Among them: ${close.slice(0, 12).map((p) => `'${p.name}'`).join(", ")}.`);
      }
      const folder = S("folder", out), before = new Map(S("files", folder).map((f) => [f.path, f.modified]));
      // The program is only the vehicle Fusion posts through. Whoever runs this throws it away
      // afterwards, so the file stays and the document gains nothing.
      const made = cam.ncPrograms.createInput(), settings = { name: program, filename: program, output_folder: folder, openInEditor: false };
      made.displayName = "Mahito post";
      for (const [key, value] of Object.entries(settings)) made.parameters.itemByName(`nc_program_${key}`).value.value = value;
      made.operations = [setup];
      const nc = cam.ncPrograms.add(made);
      nc.postConfiguration = chosen.post;
      const hint = "Some posts want a number as the program name, or a machine the setup lacks.";
      let posted = false;
      try {
        posted = nc.postProcess(adsk.cam.NCProgramPostProcessOptions.create());
      } catch (e) {
        fail("FUSION_ERROR", `The post processor failed: ${e.message}`, hint);
      }
      const files = S("files", folder).filter((f) => before.get(f.path) !== f.modified).map(({ path, bytes }) => ({ path, bytes }));
      if (!posted || files.length === 0) fail("FUSION_ERROR", `The post processor '${chosen.name}' wrote no file to ${folder}.`, hint);
      return { setup: setup.name, operations: operations.length, post: entry(chosen), files };
    },
  };
  return PARTS[what](params ?? {});
}
