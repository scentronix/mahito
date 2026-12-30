(() => {
  // Runs before every script and builds what the script sees of the host's object model.
  //
  // The host table `__mh` hands out plain values and handles; everything that looks like an API
  // (properties, methods, collections, the `adsk` namespaces) is made here from descriptions of
  // the host's classes. Every request is checked again on the other side, so nothing in this
  // file is a security boundary.
  const H = Object.freeze(__mh);
  const INDEX = /^(0|[1-9][0-9]*)$/;
  const prototypes = [];
  const hidden = (target, name, value) => Object.defineProperty(target, name, { value });

  // Edit distance, given up on past `limit`: enough to spot a typo.
  function distance(a, b, limit) {
    if (Math.abs(a.length - b.length) > limit) return limit + 1;
    let previous = Array.from({ length: b.length + 1 }, (_, j) => j);
    for (let i = 1; i <= a.length; i++) {
      const current = [i];
      for (let j = 1; j <= b.length; j++) {
        const swap = previous[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1);
        current.push(Math.min(previous[j] + 1, current[j - 1] + 1, swap));
      }
      if (Math.min(...current) > limit) return limit + 1;
      previous = current;
    }
    return previous[b.length];
  }

  // What a mistyped name was probably meant to be: a near spelling, or else a name that shares
  // its stem (`bodys` finds `bRepBodies`).
  function nearest(key, names) {
    const wanted = key.toLowerCase();
    const near = names
      .map((name) => [distance(wanted, name.toLowerCase(), 2), name])
      .filter(([d]) => d <= 2)
      .sort((a, b) => a[0] - b[0] || a[1].length - b[1].length)
      .map(([, name]) => name);
    if (near.length > 0 || wanted.length < 3) return near.slice(0, 3);
    const stem = wanted.slice(0, Math.max(3, wanted.length - 2));
    return names
      .filter((name) => name.toLowerCase().includes(stem))
      .sort((a, b) => a.length - b.length)
      .slice(0, 3);
  }

  function noMember(proto, key) {
    const near = nearest(key, proto.$members).map((name) => "'" + name + "'");
    const guess = near.length > 0 ? " Did you mean " + near.join(" or ") + "?" : "";
    return H.missing(proto.$class, key, guess);
  }

  // `await` probes `then`, which must read as undefined for an object to be awaitable as itself.
  function missingGet(key, computed) {
    if (key === "then") return undefined;
    const proto = Object.getPrototypeOf(this);
    if (computed && proto.$collection) {
      if (INDEX.test(key)) return this.item(Number(key));
      if (proto.$byName) return this.itemByName(key);
    }
    throw noMember(proto, key);
  }
  function missingSet(key) {
    throw noMember(Object.getPrototypeOf(this), key);
  }

  // A module's classes are looked up on first use and kept.
  function moduleGet(key) {
    if (key === "then") return undefined;
    const value = H.member(this.__h, key);
    Object.defineProperty(this, key, { value, enumerable: true });
    return value;
  }
  function moduleSet(key) {
    throw H.fail("READ_ONLY", "The API's namespaces cannot be assigned to (" + key + ").");
  }

  const BASE = {};
  hidden(BASE, "toString", function () { return H.label(this.__h); });
  hidden(BASE, "toJSON", function () { return H.brief(this.__h); });
  hidden(BASE, "equals", function (other) {
    return other !== null && other !== undefined && other.__h !== undefined && H.same(this.__h, other.__h);
  });

  // Whatever has `count` and `item` also iterates and takes the usual array helpers. A member the
  // API itself defines under one of these names wins.
  const COLLECTION = Object.create(BASE);
  const items = (c) => Array.from({ length: c.count }, (_, i) => c.item(i));
  Object.defineProperty(COLLECTION, "length", { get() { return this.count; } });
  hidden(COLLECTION, Symbol.iterator, function () { return items(this)[Symbol.iterator](); });
  hidden(COLLECTION, "toArray", function () { return items(this); });
  for (const name of ["map", "filter", "find", "forEach", "some", "every"]) {
    hidden(COLLECTION, name, function (...args) { return items(this)[name](...args); });
  }

  function prototype(c) {
    if (prototypes[c] !== undefined) return prototypes[c];
    const info = JSON.parse(H.class(c));
    const p = Object.create(info.collection ? COLLECTION : BASE);
    info.props.forEach((name, i) => Object.defineProperty(p, name, {
      enumerable: true,
      get() { return H.get(this.__h, i); },
      set(value) { H.set(this.__h, i, value); },
    }));
    info.methods.forEach((name, i) => hidden(p, name, function (...args) {
      if (this === undefined || this === null || this.__h === undefined) {
        throw new TypeError(name + " must be called on its object, as in object." + name + "(...)");
      }
      return H.call(this.__h, i, args);
    }));
    for (const [name, value] of info.consts) Object.defineProperty(p, name, { value, enumerable: true });
    hidden(p, "$class", c);
    hidden(p, "$members", [...info.props, ...info.methods, ...info.consts.map(([name]) => name)]);
    hidden(p, "$collection", info.collection);
    hidden(p, "$byName", info.byName);
    hidden(p, "$module", info.module);
    return (prototypes[c] = p);
  }

  // The engine calls this for every host object that enters the script.
  H.global("__mh_wrap", (h, c) => {
    const p = prototype(c);
    const object = H.dynamic(p, p.$module ? moduleGet : missingGet, p.$module ? moduleSet : missingSet);
    hidden(object, "__h", h);
    return object;
  });

  const adsk = {};
  for (const [name, module] of H.namespaces()) adsk[name] = module;
  H.global("adsk", Object.freeze(adsk));
  for (const [name, value] of H.roots()) H.global(name, value);

  // Shorthands for what nearly every script needs. The API works in centimetres and radians
  // whatever the document's units are.
  const core = adsk.core;
  H.global("point", (x = 0, y = 0, z = 0) => core.Point3D.create(x, y, z));
  H.global("vector", (x = 0, y = 0, z = 0) => core.Vector3D.create(x, y, z));
  H.global("value", (v) => (typeof v === "string" ? core.ValueInput.createByString(v) : core.ValueInput.createByReal(v)));
  H.global("collection", (list) => {
    const out = core.ObjectCollection.create();
    if (list) for (const item of list) out.add(item);
    return out;
  });
  H.global("mm", (v) => v / 10);
  H.global("inches", (v) => v * 2.54);
  H.global("deg", (v) => (v * Math.PI) / 180);

  // Every import comes through here: the script's own and those of the files it imports. `kind` is
  // 0 for a default import, 1 for all of a file, 2 for a name, 3 for nothing and 4 for `import()`.
  function load(specifier, kind, name) {
    specifier = String(specifier);
    const file = H.import(specifier);
    if (file === null) {
      try {
        return own(specifier, kind === 4 ? 1 : kind, name);
      } catch (error) {
        throw H.located(error);
      }
    }
    if (kind !== 0 && kind !== 2) return file;
    const key = kind === 0 ? "default" : name;
    if (Object.hasOwn(file, key)) return file[key];
    const near = nearest(key, Object.keys(file)).map((name) => "'" + name + "'");
    const guess = near.length > 0 ? " Did you mean " + near.join(" or ") + "?" : "";
    throw H.fail("NO_MEMBER", specifier + " has no export '" + key + "'." + guess);
  }
  // A JSON file gives its fields by name, and all of it as the default.
  const { parse } = JSON;
  function json(text) {
    const all = parse(text), exports = {};
    const add = (key, value) => Object.defineProperty(exports, key, { value, enumerable: true });
    add("default", all);
    if (all !== null && typeof all === "object" && !Array.isArray(all)) {
      for (const [key, value] of Object.entries(all)) if (key !== "default") add(key, value);
    }
    return Object.freeze(exports);
  }
  const own = H.importer((specifier, kind, name) => {
    if (kind !== 4) return load(specifier, kind, name);
    try {
      return Promise.resolve(load(specifier, kind));
    } catch (error) {
      return Promise.reject(error);
    }
  }, json);
  H.global("__mh_import", load);
  H.global("__mh_stack", () => new Error().stack);

  // `ma`: the script's parameters, the API's documentation, and the built-in scripts it can call.
  const ma = {
    params: H.params(),
    describe: (target, limit) => (target !== null && target !== undefined && target.__h !== undefined
      ? H.members(target.__h)
      : H.describe(String(target), limit)),
  };
  H.global("__mh_library", (library) => {
    for (const [name, run] of Object.entries(library)) ma[name] = (params = {}) => run(params);
    H.global("ma", Object.freeze(ma));
  });

  // What a script returns crosses back as JSON. A host object in it becomes a short description
  // of itself rather than an empty object.
  function plain(value, depth, seen) {
    if (value === null || value === undefined) return null;
    const type = typeof value;
    if (type === "number" || type === "string" || type === "boolean") return value;
    if (type === "bigint") return String(value);
    if (type !== "object") return null;
    if (value.__h !== undefined) return H.brief(value.__h);
    if (depth > 64) throw new RangeError("The script's result is nested more than 64 levels deep.");
    if (seen.has(value)) return "[circular]";
    seen.add(value);
    const inner = (item) => plain(item, depth + 1, seen);
    let result;
    if (Array.isArray(value)) result = value.map(inner);
    else if (value instanceof Set) result = Array.from(value, inner);
    else if (value instanceof Date) result = value.toISOString();
    else if (value instanceof Error) result = { error: value.message, code: value.code };
    else {
      result = {};
      const entries = value instanceof Map ? value : Object.entries(value);
      for (const [key, item] of entries) result[String(key)] = inner(item);
    }
    seen.delete(value);
    return result;
  }
  // Says which error the script ends with, and changes nothing about it, whatever the script did to
  // promises.
  const then = Function.prototype.call.bind(Promise.prototype.then);
  H.global("__mh_ended", (run) => {
    try {
      then(run, undefined, H.ended);
    } catch {}
    return run;
  });
  H.global("__mh_out", (value) => plain(value, 0, new Set()));
})();
