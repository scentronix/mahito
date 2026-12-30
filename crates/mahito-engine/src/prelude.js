(() => {
  // Mahito's prelude: runs before every script and builds what the script sees of Fusion.
  //
  // The host table `__mh` only hands out plain values and wrapped objects. Everything that looks
  // like Fusion's API (properties, methods, collections, the `adsk` namespaces) is built here from
  // the type descriptions the host reflects out of the running Fusion. The host checks every call
  // again on its side, so nothing in this file is a security boundary.
  const H = __mh;
  Object.freeze(H);
  const protos = [];
  const INDEX = /^(0|[1-9][0-9]*)$/;

  function hidden(target, name, value) {
    Object.defineProperty(target, name, { value });
  }

  function hostError(code, message, fields) {
    return H.fail(code, message, fields ? fields.member : undefined);
  }

  // Edit distance, given up on past `limit`: enough to spot a typo.
  function distance(a, b, limit) {
    if (Math.abs(a.length - b.length) > limit) return limit + 1;
    let previous = [];
    for (let j = 0; j <= b.length; j++) previous.push(j);
    for (let i = 1; i <= a.length; i++) {
      const current = [i];
      let best = i;
      for (let j = 1; j <= b.length; j++) {
        const cost = a[i - 1] === b[j - 1] ? 0 : 1;
        const d = Math.min(previous[j] + 1, current[j - 1] + 1, previous[j - 1] + cost);
        current.push(d);
        if (d < best) best = d;
      }
      if (best > limit) return limit + 1;
      previous = current;
    }
    return previous[b.length];
  }

  // The names a mistyped one was probably meant to be: a near spelling first, then names that
  // share its start or its stem (`bodys` finds `bRepBodies`).
  function nearest(key, names) {
    const wanted = key.toLowerCase();
    const scored = [];
    for (const name of names) {
      const lower = name.toLowerCase();
      const d = lower === wanted ? 0 : distance(wanted, lower, 2);
      if (d <= 2) scored.push([d, name]);
    }
    scored.sort((a, b) => a[0] - b[0] || a[1].length - b[1].length);
    const found = scored.map((entry) => entry[1]);
    if (found.length === 0 && wanted.length >= 3) {
      const stem = wanted.slice(0, Math.max(3, wanted.length - 2));
      const related = names.filter((name) => name.toLowerCase().includes(stem));
      related.sort((a, b) => a.length - b.length);
      found.push(...related);
    }
    return found.slice(0, 3);
  }

  function noMember(proto, key) {
    const near = nearest(key, proto.$members);
    let message = proto.$type + " has no member '" + key + "'.";
    if (near.length > 0) message += " Did you mean " + near.map((name) => "'" + name + "'").join(" or ") + "?";
    message += ' ma.describe("' + proto.$type + '") lists its members.';
    return hostError("NO_MEMBER", message, { member: proto.$type + "." + key });
  }

  // Reads of a name a wrapped object does not have. `await` probes `then`, which must read as
  // undefined for a wrapped object to be awaitable as a plain value.
  function missingGet(key, computed) {
    if (key === "then") return undefined;
    const proto = Object.getPrototypeOf(this);
    if (computed && proto.$coll) {
      if (INDEX.test(key)) return this.item(Number(key));
      if (proto.$byName) return this.itemByName(key);
    }
    throw noMember(proto, key);
  }

  function missingSet(key) {
    throw noMember(Object.getPrototypeOf(this), key);
  }

  // A module's classes are looked up by name on first use and kept on its wrapper.
  function moduleGet(key) {
    if (key === "then") return undefined;
    const value = H.member(this.__h, key);
    Object.defineProperty(this, key, { value, enumerable: true });
    return value;
  }

  function moduleSet(key) {
    throw hostError("READ_ONLY", "Fusion's API namespaces cannot be assigned to (" + key + ").");
  }

  const BASE = {};
  hidden(BASE, "toString", function () {
    return H.label(this.__h);
  });
  hidden(BASE, "toJSON", function () {
    return H.brief(this.__h);
  });
  hidden(BASE, "equals", function (other) {
    return other !== null && other !== undefined && other.__h !== undefined && H.eq(this.__h, other.__h);
  });

  // Collections (anything with `count` and `item`) also iterate and take the usual array helpers.
  // A member Fusion itself defines under one of these names wins.
  const COLL = Object.create(BASE);
  function items(collection) {
    const out = [];
    const count = collection.count;
    for (let i = 0; i < count; i++) out.push(collection.item(i));
    return out;
  }
  Object.defineProperty(COLL, "length", {
    get() {
      return this.count;
    },
  });
  hidden(COLL, Symbol.iterator, function () {
    return items(this)[Symbol.iterator]();
  });
  hidden(COLL, "toArray", function () {
    return items(this);
  });
  for (const name of ["map", "filter", "find", "forEach", "some", "every"]) {
    hidden(COLL, name, function (...args) {
      return items(this)[name](...args);
    });
  }

  function proto(t) {
    let p = protos[t];
    if (p !== undefined) return p;
    const info = JSON.parse(H.type(t));
    p = Object.create(info.coll ? COLL : BASE);
    const members = [];
    info.props.forEach((d, i) => {
      members.push(d[0]);
      Object.defineProperty(p, d[0], {
        enumerable: true,
        get() {
          return H.get(this.__h, i);
        },
        set(value) {
          H.set(this.__h, i, value);
        },
      });
    });
    info.methods.forEach((d, i) => {
      const name = d[0];
      members.push(name);
      hidden(p, name, function (...args) {
        if (this === undefined || this === null || this.__h === undefined) {
          throw new TypeError(name + " must be called on its object, as in object." + name + "(...)");
        }
        return H.call(this.__h, i, args);
      });
    });
    for (const d of info.consts) {
      members.push(d[0]);
      Object.defineProperty(p, d[0], { value: d[1], enumerable: true });
    }
    hidden(p, "$type", info.name);
    hidden(p, "$kind", info.kind);
    hidden(p, "$members", members);
    hidden(p, "$coll", info.coll);
    hidden(p, "$byName", info.byName);
    protos[t] = p;
    return p;
  }

  // The host calls this for every Fusion object that enters the script.
  function wrap(h, t) {
    const p = proto(t);
    const isModule = p.$kind === "m";
    const object = H.hi(p, isModule ? moduleGet : missingGet, isModule ? moduleSet : missingSet);
    hidden(object, "__h", h);
    return object;
  }
  H.global("__mh_wrap", wrap);

  const adsk = {};
  for (const name of H.namespaces()) adsk[name] = H.ns(name);
  Object.freeze(adsk);
  H.global("adsk", adsk);
  for (const name of H.roots()) H.global(name, H.root(name));

  // Shorthands for what nearly every script needs. Fusion's API works in centimetres and
  // radians whatever the document's units are.
  const core = adsk.core;
  if (core !== undefined) {
    H.global("point", (x = 0, y = 0, z = 0) => core.Point3D.create(x, y, z));
    H.global("vector", (x = 0, y = 0, z = 0) => core.Vector3D.create(x, y, z));
    H.global("value", (v) =>
      typeof v === "string" ? core.ValueInput.createByString(v) : core.ValueInput.createByReal(v),
    );
    H.global("collection", (list) => {
      const out = core.ObjectCollection.create();
      if (list) for (const item of list) out.add(item);
      return out;
    });
  }
  H.global("mm", (v) => v / 10);
  H.global("inches", (v) => v * 2.54);
  H.global("deg", (v) => (v * Math.PI) / 180);

  // `ma`: Mahito's own commands, the same ones the CLI and the MCP server run.
  const ma = {
    params: H.params(),
    // A Fusion object: its members. A name: the API documentation, from the `describe` command.
    describe: (target) =>
      target !== null && target !== undefined && target.__h !== undefined
        ? H.describe(target.__h)
        : H.cmd("describe", typeof target === "string" ? { target } : target),
  };
  for (const name of H.commands()) {
    if (name === "describe") continue;
    const path = name.split(".");
    let at = ma;
    for (const part of path.slice(0, -1)) {
      if (at[part] === undefined) at[part] = {};
      at = at[part];
    }
    at[path[path.length - 1]] = (params) => H.cmd(name, params === undefined ? {} : params);
  }
  for (const key of Object.keys(ma)) if (typeof ma[key] === "object" && ma[key] !== null && key !== "params") Object.freeze(ma[key]);
  Object.freeze(ma);
  H.global("ma", ma);

  // What a script returns crosses back as JSON. A Fusion object in it becomes a short
  // description of itself rather than an empty object.
  function out(value, depth, seen) {
    if (value === null || value === undefined) return null;
    const type = typeof value;
    if (type === "number" || type === "string" || type === "boolean") return value;
    if (type === "bigint") return String(value);
    if (type !== "object") return null;
    if (value.__h !== undefined) return H.brief(value.__h);
    if (depth > 64) throw new RangeError("The script's result is nested more than 64 levels deep.");
    if (seen.has(value)) return "[circular]";
    seen.add(value);
    let result;
    if (Array.isArray(value)) {
      result = value.map((item) => out(item, depth + 1, seen));
    } else if (value instanceof Map) {
      result = {};
      for (const [key, item] of value) result[String(key)] = out(item, depth + 1, seen);
    } else if (value instanceof Set) {
      result = Array.from(value, (item) => out(item, depth + 1, seen));
    } else if (value instanceof Date) {
      result = value.toISOString();
    } else if (value instanceof Error) {
      result = { error: value.message, code: value.code };
    } else {
      result = {};
      for (const key of Object.keys(value)) result[key] = out(value[key], depth + 1, seen);
    }
    seen.delete(value);
    return result;
  }
  H.global("__mh_out", (value) => out(value, 0, new Set()));
})();
