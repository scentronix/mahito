// Finds the component or the body that is meant by name. A component is seen where it is placed: of several
// places, the first. `parts` has the components in it with itself, once each, and `bodies` all that are in it,
// each with the place `p` of its own component.
({ component, body }, S) => {
  const fail = (message, hint) => S("fail", "BAD_PARAMS", message, hint);
  if (design === null) S("fail", "NO_DESIGN", `${doc.name} has no design to look at.`);
  const root = design.rootComponent;
  const places = [{ at: root, of: root }, ...root.allOccurrences.toArray().map((at) => ({ at, of: at.component }))];
  const known = (names) => (names.length === 0 ? "There are none." : `There are: ${[...new Set(names)].slice(0, 30).join(", ")}.`);
  // Two components can have one name, so it does not tell whether two places are of the same.
  const components = (list) => list.reduce((kept, p) => (kept.some((k) => k.of.equals(p.of)) ? kept : [...kept, p]), []);
  const RENAME = "Nothing else tells components of one name apart here: give one another name first, with component.name in a script.";

  const called = component === undefined ? [places[0]] : components(places.filter((p) => p.of.name === component));
  if (called.length === 0) fail(`There is no component named '${component}'.`, known(places.map((p) => p.of.name)));
  if (called.length > 1) {
    const where = called.map((p) => (p.at === root ? "the design itself" : p.at.fullPathName));
    fail(`There are ${called.length} components named '${component}': ${where.join(", ")}.`, RENAME);
  }
  const [place] = called;
  const inside = place.at === root ? places
    : [place, ...places.slice(1).filter((p) => p.at.fullPathName.startsWith(`${place.at.fullPathName}+`))];
  const parts = () => components(inside).map((p) => p.of);
  const bodies = () => inside.flatMap((p) => p.at.bRepBodies.toArray().map((one) => ({ p, one, name: one.name })));
  if (body === undefined) return { ...place, parts, bodies, shown: [place.at] };

  const all = bodies(), named = all.filter((b) => b.name === body);
  if (named.length === 0) fail(`There is no body named '${body}'${component === undefined ? "" : ` in ${component}`}.`, known(all.map((b) => b.name)));
  const homes = components(named.map((b) => b.p)).map((p) => p.of.name);
  if (homes.length > 1 && (component === undefined || named[0].p !== place)) {
    const ways = homes.filter((name) => homes.indexOf(name) === homes.lastIndexOf(name));
    const hint = [ways.length > 0 ? `Name one of these as the component: ${ways.join(", ")}.` : "", ways.length < homes.length ? RENAME : ""];
    fail(`There is a body named '${body}' in each of: ${homes.join(", ")}.`, hint.join(" ").trim());
  }
  const own = named.filter((b) => b.p === named[0].p);
  return { ...named[0].p, parts, bodies: () => own, shown: own.map((b) => b.one) };
}
