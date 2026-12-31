// The sheet metal of a push. Its flanges, unfolds and refolds are made by calls that Fusion's API marks as a preview,
// which "may change in future releases". They are all in this file, and `check` asks whether those in `PREVIEW` are there, though
// not what they take. In Fusion 2707.1.38, the last one that the parity cases ran in, they made what Mahito makes.
({ outline, components, sketches, done, amount, ready, later, christen, profileAt, edgeAt, faceAt, firstOf, forward }) => {
  const F = adsk.fusion, C = adsk.core;
  const PREVIEW = {
    FlangeFeatures: ["createBaseFlangeInput", "createEdgeFlangeInput", "createContourFlangeInput", "add"],
    BaseFlangeInput: ["orientation"],
    EdgeFlangeInput: ["edgeDefinitions", "angle", "bendPositionType", "heightDatumType", "isFlipped", "isMiteredCorners", "bendRadiusOverride"],
    FlangeEdgeDefinitions: ["addFullLengthEdge", "addSymmetricEdge", "addTwoSidedEdge", "addTwoOffsetsEdge"],
    ContourFlangeInput: ["orientation", "setSymmetricDirection", "setTwoSidesDirection", "bendRadiusOverride"],
    BendRadiusOverride: ["setOverride"],
    UnfoldFeatures: ["createInput", "add"], UnfoldFeatureInput: ["bendFaces", "isUnfoldAllBends"],
    RefoldFeatures: ["createInput", "add"],
  };
  // What of all that this program does not have. It is looked up in the API, so no design has to be open.
  const check = () => Object.entries(PREVIEW).flatMap(([name, wanted]) => {
    let all = {};
    try { all = ma.describe(`adsk.fusion.${name}`); } catch {}
    const has = [...(all.properties ?? []), ...(all.methods ?? [])].map((line) => /^\w+/.exec(line)[0]);
    return wanted.filter((member) => !has.includes(member)).map((member) => `${name}.${member}`);
  });

  // --- rules -----------------------------------------------------------------------------------

  const TWO = { round: "Round", square: "Square", tear: "Tear", trim: "TrimToBend", linear: "LinearWeld", arc: "ArcWeld", laser: "LaserWeld" };
  const word = (text) => text[0].toUpperCase() + text.slice(1);
  const ruled = new Map(), set = new Set();
  // Gives a component its rule, if it can have one yet: any but one made for sheet metal gets its first with its first flange.
  const rule = (id) => {
    const want = outline.rules?.find((r) => r.id === outline.components.find((c) => c.id === id).rule), component = components.get(id);
    if (want === undefined || set.has(id)) return;
    let own;
    try { own = component.activeSheetMetalRule; } catch { return; }
    if (own === null) return;
    set.add(id);
    if (ruled.has(want.id)) { component.activeSheetMetalRule = ruled.get(want.id); return; }
    ruled.set(want.id, own);
    if (own.name !== want.name) own.name = want.name;
    const { relief, two, three } = want;
    const texts = {
      thickness: want.thickness, bendRadius: want.radius, gap: want.gap, reliefWidth: relief.width, reliefDepth: relief.depth,
      reliefRemnant: relief.remnant, twoBendReliefSize: two.size, threeBendReliefRadius: three.radius,
    };
    for (const [key, text] of Object.entries(texts)) {
      if (own[key].expression === text) continue;
      if (ready(text)) own[key].expression = text; else later.push([own[key], text]);
    }
    const kinds = {
      kFactor: want.k, reliefShape: F.BendReliefShapes[`${word(relief.shape)}BendReliefShape`], twoBendReliefShape: F.TwoBendReliefShapes[`${TWO[two.shape]}TwoBendReliefShape`],
      twoBendReliefPlacement: F.TwoBendReliefPlacements[`${two.placement === "none" ? "No" : word(two.placement)}TwoBendReliefPlacement`],
      threeBendReliefShape: F.ThreeBendReliefShapes[`${{ none: "NoReplacement", intersection: "Intersection", full: "FullRound", radius: "RoundWithRadius" }[three.shape]}ThreeBendReliefShape`],
    };
    for (const [key, value] of Object.entries(kinds)) if (own[key] !== value) own[key] = value;
  };

  // The components that could not be given theirs.
  const unruled = () => outline.components.filter((c) => c.rule !== undefined && components.has(c.id) && !set.has(c.id));

  // --- features ----------------------------------------------------------------------------------

  const position = (name) => F.BendPositionTypes[`${{ outside: "Outside", inside: "Inside", start: "StartEdge", tangent: "TangentToSide" }[name]}BendPositionType`];
  const facing = (input, side) => { input.orientation = F.FlangeOrientations[`${{ one: "SideOne", two: "SideTwo", centre: "Centered" }[side]}FlangeOrientation`]; };
  const rounded = (input, radius) => { if (radius) input.bendRadiusOverride.setOverride(amount(radius)); };
  const HEMS = { flat: ["length"], open: ["length", "gap"], rolled: ["radius", "angle"], teardrop: ["radius", "length", "gap"], rope: ["length", "gap", "radius"], double: ["gap", "length", "setback"] };

  const MAKE = {
    base({ flangeFeatures: list }, f) {
      const input = list.createBaseFlangeInput(f.profiles.map(profileAt));
      facing(input, f.side);
      return list.add(input);
    },
    edge({ flangeFeatures: list }, f) {
      const input = list.createEdgeFlangeInput(f.edges.map((e) => edgeAt(e.edge)), amount(f.distance)), on = input.edgeDefinitions;
      if (f.edges.some((e) => e.width !== "full")) {
        // In the order they have in the document.
        for (const { edge, width } of f.edges) {
          const own = edgeAt(edge), [[how, by]] = width === "full" ? [["full", []]] : Object.entries(width);
          for (let i = on.count - 1; i >= 0; i -= 1) if (on.item(i).edge.equals(own)) on.item(i).deleteMe();
          const lengths = [by].flat().map(amount);
          on[{ full: "addFullLengthEdge", symmetric: "addSymmetricEdge", sides: "addTwoSidedEdge", offsets: "addTwoOffsetsEdge" }[how]](own, ...lengths);
        }
      }
      input.angle = amount(f.angle);
      input.bendPositionType = position(f.position);
      input.heightDatumType = F.FlangeHeightDatumTypes[`${{ inner: "InnerFaces", outer: "OuterFaces", tangent: "TangentToBend" }[f.datum]}FlangeHeightDatumType`];
      input.isFlipped = f.flipped === true;
      input.isMiteredCorners = f.mitred;
      rounded(input, f.radius);
      const made = list.add(input);
      if (f.edges.some((e) => e.width !== "full")) {
        // The edges and their widths can only be read from right before it.
        made.timelineObject.rollTo(true);
        f.edges.forEach(({ width }, i) => {
          if (width === "full") return;
          const [[how, by]] = Object.entries(width), one = made.definition.edgeDefinitions.item(i);
          const names = { symmetric: ["width"], sides: ["distanceOne", "distanceTwo"], offsets: ["offsetOne", "offsetTwo"] }[how];
          [by].flat().forEach((q, j) => christen(one[names[j]], q));
        });
        forward();
      }
      christen(made.definition.distance, f.distance); christen(made.definition.angle, f.angle);
      if (f.radius) christen(made.bendRadiusOverride.bendRadius, f.radius);
      return made;
    },
    contour({ flangeFeatures: list }, f, component) {
      const { curves } = sketches.get(f.sketch), [[how, by]] = Object.entries(f.reach), [one, two] = [by].flat();
      const input = list.createContourFlangeInput([component.createOpenProfile(collection(f.curves.map((id) => curves.get(id))), false)], amount(one));
      facing(input, f.side);
      if (how === "symmetric") input.setSymmetricDirection(amount(one));
      else if (how === "sides") input.setTwoSidesDirection(amount(one), amount(two));
      rounded(input, f.radius);
      const made = list.add(input);
      christen(made.definition.distance, one);
      if (two) christen(made.definition.distanceTwo, two);
      if (f.radius) christen(made.bendRadiusOverride.bendRadius, f.radius);
      return made;
    },
    hem({ hemFeatures: list }, f) {
      const [[kind, given]] = Object.entries(f.shape), input = list.createHemFeatureInput();
      input[`set${word(kind)}Hem`](edgeAt(f.edge), ...HEMS[kind].map((key) => amount(given[key])), f.flipped === true, position(f.position));
      const made = list.add(input);
      for (const key of HEMS[kind]) christen(made.definition[key], given[key]);
      return made;
    },
    unfold({ unfoldFeatures: list }, f) {
      const input = list.createInput(faceAt(f.still));
      if (f.bends) input.bendFaces = f.bends.map(faceAt); else input.isUnfoldAllBends = true;
      return list.add(input);
    },
    refold({ refoldFeatures: list }, f) {
      const made = list.add(list.createInput(done.get(f.unfold)));
      // Until it computes again, Fusion shows the part on its other side, and what comes after would miss it.
      design.computeAll(); forward();
      return made;
    },
  };
  const make = (component, f) => {
    // A new flange goes into the active component, whichever component's collection makes it.
    const within = firstOf(f.component);
    if (within === null) design.activateRootComponent(); else within.activate();
    rule(f.component);
    const made = MAKE[f.makes](component.features, f, component);
    rule(f.component);
    return made;
  };
  return { check, make, rule, unruled };
}
