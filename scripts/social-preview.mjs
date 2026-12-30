#!/usr/bin/env node
// Draws assets/social-preview.png, the card that sites show for a link to the repository: the
// bearing block of the examples as Mahito models it, in the colours and the thick ink of the logo.
// GitHub takes the card by hand only, in the repository's settings under Social preview.
//
// Needs Node.js 22.2 or newer, Chrome, `ma` on the path and the network, for the font. MA and CHROME
// name other programs.
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import zlib from "node:zlib";

const repository = path.join(import.meta.dirname, "..");
const FONT = "https://cdn.jsdelivr.net/npm/@fontsource-variable/outfit@6.0.1/files/outfit-latin-wght-normal.woff2";

const hex = (code) => [1, 3, 5].map((i) => parseInt(code.slice(i, i + 2), 16));
const INK = "#1b1722", CREAM = "#f6efe2", SUN = "#ffc928";
const ink = hex(INK), cream = hex(CREAM), sun = hex(SUN), amber = hex("#e8a800"), well = hex("#19a99f");
// Each side of the logo's cube, from one end of its gradient to the other.
const TOP = ["#5fe6d2", "#2fd0be"].map(hex), LEFT = ["#7a5cff", "#9b83ff"].map(hex), RIGHT = ["#5238d6", "#6b50ec"].map(hex);

const folder = mkdtempSync(path.join(tmpdir(), "mahito-social-preview-"));
try {
  const { mesh, timeline } = model();
  const font = await fetch(FONT);
  if (!font.ok) throw new Error(`${FONT}: ${font.status}`);
  const page = path.join(folder, "card.html"), picture = path.join(folder, "card.png");
  writeFileSync(page, card(draw(mesh), timeline, Buffer.from(await font.arrayBuffer())));
  const chrome = spawnSync(process.env.CHROME ?? "google-chrome-stable", [
    "--headless=new", "--disable-gpu", "--hide-scrollbars", `--user-data-dir=${path.join(folder, "chrome")}`,
    "--window-size=1280,640", `--screenshot=${picture}`, `file://${page}`,
  ], { encoding: "utf8" });
  if (chrome.error) throw chrome.error;
  // Chrome exits with 0 also when it took no picture.
  if (chrome.status !== 0 || !existsSync(picture)) {
    throw new Error(`Chrome took no picture (${chrome.signal ?? chrome.status}): ${chrome.stderr}`);
  }
  copyFileSync(picture, path.join(repository, "assets/social-preview.png"));
} finally {
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
}

/** The bearing block as a fine mesh, and the kinds of the steps in its timeline. */
function model() {
  // It runs in another folder than the one MA is given in.
  const name = process.env.MA ?? "ma", program = path.basename(name) === name ? name : path.resolve(name);
  const ma = (...args) => JSON.parse(execFileSync(program, args, { cwd: folder, encoding: "utf8" }));
  copyFileSync(path.join(repository, "examples/bearing-block.js"), path.join(folder, "bearing-block.js"));
  ma("new", "bearing-block");
  ma("run", "bearing-block.js");
  ma("run", "-e", `const options = design.exportManager.createSTLExportOptions(root, "part.stl")
    options.meshRefinement = adsk.fusion.MeshRefinementSettings.MeshRefinementHigh
    return design.exportManager.execute(options)`);
  const timeline = ma("inspect", "timeline").timeline.items.map((item) => item.type.replace(/^adsk\.fusion\.|Feature$/g, ""));
  return { mesh: readFileSync(path.join(folder, "part.stl")), timeline };
}

/** An STL file seen from the front right above, as a PNG with nothing behind it. */
function draw(stl) {
  const WIDTH = 1240, MARGIN = 26, FINE = 3; // FINE by FINE samples in a pixel
  const LINE = 5 * FINE, OUTLINE = 15 * FINE, RIM = 10 * FINE;

  const sub = (a, b) => a.map((v, i) => v - b[i]);
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const unit = (a) => a.map((v) => v / (Math.hypot(...a) || 1));

  // Every corner once, so that triangles know their neighbours.
  const points = [], triangles = [], known = new Map();
  for (let i = 0; i < stl.readUInt32LE(80); i++) {
    const triangle = [0, 1, 2].map((corner) => {
      const point = [0, 1, 2].map((axis) => stl.readFloatLE(84 + 50 * i + 12 + 12 * corner + 4 * axis));
      const key = point.map((v) => Math.round(v * 1e3)).join();
      if (!known.has(key)) known.set(key, points.push(point) - 1);
      return known.get(key);
    });
    if (new Set(triangle).size === 3) triangles.push(triangle);
  }
  const areas = triangles.map(([a, b, c]) => cross(sub(points[b], points[a]), sub(points[c], points[a])));
  const normals = areas.map(unit);

  // A round face is smooth over its facets, up to a crease.
  const CREASE = Math.cos((25 * Math.PI) / 180);
  const around = points.map(() => []);
  triangles.forEach((triangle, i) => triangle.forEach((corner) => around[corner].push(i)));
  const smooth = triangles.map((triangle, i) => triangle.map((corner) => unit(around[corner]
    .filter((j) => dot(normals[j], normals[i]) > CREASE)
    .reduce((sum, j) => sum.map((v, axis) => v + areas[j][axis]), [0, 0, 0]))));

  // Isometric, like the logo.
  const eye = unit([1, -1, 1]), right = unit([1, 1, 0]), up = cross(eye, right);
  const flat = points.map((point) => [dot(point, right), -dot(point, up), dot(point, eye)]);
  const low = [0, 1].map((axis) => Math.min(...flat.map((p) => p[axis])));
  const high = [0, 1].map((axis) => Math.max(...flat.map((p) => p[axis])));
  const scale = (WIDTH - 2 * MARGIN) / (high[0] - low[0]);
  const HEIGHT = Math.ceil((high[1] - low[1]) * scale + 2 * MARGIN);
  const w = WIDTH * FINE, h = HEIGHT * FINE;
  const seen = flat.map((p) => [(p[0] - low[0]) * scale * FINE + MARGIN * FINE, (p[1] - low[1]) * scale * FINE + MARGIN * FINE, p[2]]);

  // The faces.
  const colours = new Uint8ClampedArray(w * h * 4), depth = new Float32Array(w * h).fill(-1e9);
  const facing = normals.map((normal) => dot(normal, eye) > 1e-6);
  triangles.forEach((triangle, i) => {
    if (!facing[i]) return;
    const [a, b, c] = triangle.map((corner) => seen[corner]);
    const area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if (Math.abs(area) < 1e-9) return;
    const span = (axis, end) => [Math.max(0, Math.floor(Math.min(a[axis], b[axis], c[axis]))), Math.min(end - 1, Math.ceil(Math.max(a[axis], b[axis], c[axis])))];
    const [left, last] = span(0, w), [top, bottom] = span(1, h);
    for (let y = top; y <= bottom; y++) for (let x = left; x <= last; x++) {
      const dx = x + 0.5 - a[0], dy = y + 0.5 - a[1];
      const v = (dx * (c[1] - a[1]) - dy * (c[0] - a[0])) / area, u = ((b[0] - a[0]) * dy - (b[1] - a[1]) * dx) / area;
      const weights = [1 - u - v, v, u];
      if (weights.some((weight) => weight < -1e-4)) continue;
      const z = weights[0] * a[2] + v * b[2] + u * c[2], at = y * w + x;
      if (z <= depth[at]) continue;
      depth[at] = z;
      const blend = (of) => [0, 1, 2].map((axis) => weights.reduce((sum, weight, corner) => sum + weight * of(corner)[axis], 0));
      colours.set([...paint(blend((corner) => points[triangle[corner]]), unit(blend((corner) => smooth[i][corner]))), 255], at * 4);
    }
  });
  const covered = Uint8Array.from({ length: w * h }, (_, at) => (colours[at * 4 + 3] ? 1 : 0));

  // The ink, on creases and where the part turns away. A dot is drawn whole if its middle is in sight.
  const inSight = ([x, y, z]) => {
    for (let dy = -2; dy <= 2; dy++) for (let dx = -2; dx <= 2; dx++) {
      const column = Math.round(x) + dx, row = Math.round(y) + dy;
      if (column < 0 || row < 0 || column >= w || row >= h || depth[row * w + column] <= z + 0.35) return true;
    }
    return false;
  };
  const edges = new Map();
  triangles.forEach((triangle, i) => triangle.forEach((from, corner) => {
    const to = triangle[(corner + 1) % 3], key = `${Math.min(from, to)},${Math.max(from, to)}`;
    edges.set(key, [...(edges.get(key) ?? []), i]);
  }));
  const dots = [];
  for (const [key, [one, other]] of edges) {
    const crease = other === undefined || dot(normals[one], normals[other]) < CREASE;
    if (!(facing[one] || facing[other]) || !(crease || facing[one] !== facing[other])) continue;
    const [from, to] = key.split(",").map((corner) => seen[corner]);
    const steps = Math.max(1, Math.ceil(Math.hypot(to[0] - from[0], to[1] - from[1]) / 1.5));
    for (let i = 0; i <= steps; i++) dots.push(from.map((v, axis) => v + ((to[axis] - v) * i) / steps));
  }
  for (const [cx, cy] of dots.filter(inSight)) {
    for (let y = Math.max(0, Math.floor(cy - LINE)); y <= Math.min(h - 1, cy + LINE); y++) {
      for (let x = Math.max(0, Math.floor(cx - LINE)); x <= Math.min(w - 1, cx + LINE); x++) {
        if ((x + 0.5 - cx) ** 2 + (y + 0.5 - cy) ** 2 <= LINE * LINE) colours.set([...ink, 255], (y * w + x) * 4);
      }
    }
  }

  // Around the part a thicker line, and around that the logo's rim.
  const away = distances(covered, w, h);
  for (let at = 0; at < w * h; at++) {
    if (covered[at]) continue;
    colours.set(away[at] <= OUTLINE ? [...ink, 255] : away[at] <= OUTLINE + RIM ? [...cream, 255] : [0, 0, 0, 0], at * 4);
  }

  return png(WIDTH, HEIGHT, (x, y) => {
    const sum = [0, 0, 0, 0];
    for (let dy = 0; dy < FINE; dy++) for (let dx = 0; dx < FINE; dx++) {
      const at = ((y * FINE + dy) * w + x * FINE + dx) * 4;
      if (!colours[at + 3]) continue;
      for (const channel of [0, 1, 2]) sum[channel] += colours[at + channel];
      sum[3]++;
    }
    return sum[3] ? [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], (sum[3] / FINE / FINE) * 255] : sum;
  });
}

/** The colour of the bearing block at a point, in millimetres. The seat of the bearing is the logo's eye. */
function paint([x, y, z], normal) {
  const mix = (from, to, t) => from.map((v, i) => v + (to[i] - v) * t);
  const within = (t) => Math.min(1, Math.max(0, t));
  const fromAxis = Math.hypot(x, z - 38);
  if (z > 13 && fromAxis < 17.2) {
    if (Math.abs(normal[1]) > 0.3) return cream; // the broken edge, and the shoulder behind the bearing
    return fromAxis > 13 ? mix(sun, amber, within((y + 17) / 17) * 0.9) : ink;
  }
  const inScrewHole = Math.hypot(Math.abs(x) - 37, Math.abs(y) - 10) < 5.05 && z < 11.99;
  if (inScrewHole) return Math.abs(normal[2]) > 0.9 ? ink : well;
  // Where a face looks says how much it has of each side of the cube.
  const share = [Math.max(0, normal[2]) ** 2, Math.max(0, -normal[1]) ** 2, Math.max(0, normal[0]) ** 2];
  const whole = share[0] + share[1] + share[2] || 1, down = 1 - z / 62;
  const sides = [mix(...TOP, within(0.5 + (x - y) / 110)), mix(...LEFT, down), mix(...RIGHT, down)];
  return [0, 1, 2].map((i) => sides.reduce((sum, side, j) => sum + side[i] * share[j], 0) / whole);
}

/** How far every sample is from the nearest one that is set: Felzenszwalb and Huttenlocher's transform. */
function distances(set, w, h) {
  const squares = Float64Array.from(set, (v) => (v ? 0 : 1e12));
  const pass = (length, index) => {
    const line = Float64Array.from({ length }, (_, i) => squares[index(i)]);
    const lowest = new Int32Array(length), until = new Float64Array(length + 1);
    let k = 0;
    until[0] = -1e20;
    until[1] = 1e20;
    for (let i = 1; i < length; i++) {
      let crossing;
      do {
        const j = lowest[k];
        crossing = (line[i] + i * i - line[j] - j * j) / (2 * i - 2 * j);
      } while (crossing <= until[k] && --k > -1);
      lowest[++k] = i;
      until[k] = crossing;
      until[k + 1] = 1e20;
    }
    k = 0;
    for (let i = 0; i < length; i++) {
      while (until[k + 1] < i) k++;
      squares[index(i)] = (i - lowest[k]) ** 2 + line[lowest[k]];
    }
  };
  for (let x = 0; x < w; x++) pass(h, (i) => i * w + x);
  for (let y = 0; y < h; y++) pass(w, (i) => y * w + i);
  return squares.map(Math.sqrt);
}

function png(width, height, pixel) {
  const rows = Buffer.alloc((width * 4 + 1) * height); // each row begins with its filter, none
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) rows.set(pixel(x, y), y * (width * 4 + 1) + 1 + x * 4);
  const chunk = (name, data) => {
    const named = Buffer.concat([Buffer.from(name), data]), size = Buffer.alloc(4), sum = Buffer.alloc(4);
    size.writeUInt32BE(data.length);
    sum.writeUInt32BE(zlib.crc32(named));
    return Buffer.concat([size, named, sum]);
  };
  const header = Buffer.from([0, 0, 0, 0, 0, 0, 0, 0, 8, 6, 0, 0, 0]); // 8 bits of red, green, blue and alpha
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([signature, chunk("IHDR", header), chunk("IDAT", zlib.deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
}

function card(part, timeline, font) {
  const inline = (type, data) => `data:${type};base64,${data.toString("base64")}`;
  const icons = {
    Sketch: `<path d="M8 27L27 27L27 8Z"/>`,
    Extrude: `<path d="M9 22L18 27L27 22L18 17Z"/><path d="M18 17V6M13.5 10.5L18 6L22.5 10.5"/>`,
    Fillet: `<path d="M8 27H27V24C27 15 20 8 11 8H8Z"/>`,
    Hole: `<circle cx="17.5" cy="17.5" r="10"/><circle cx="17.5" cy="17.5" r="3.6" fill="${INK}"/>`,
    Chamfer: `<path d="M8 27H27V18L17 8H8Z"/>`,
  };
  const steps = timeline.map((kind) => {
    if (!icons[kind]) throw new Error(`there is no icon for ${kind}`);
    return `<svg class="${kind}" viewBox="0 0 35 35">${icons[kind]}</svg>`;
  });
  // Without the room the logo keeps around itself.
  const logo = readFileSync(path.join(repository, "assets/logo/mahito-dark.svg"), "utf8").replace('viewBox="0 0 1768 512"', 'viewBox="37 27 1701 458"');
  return `<!doctype html><meta charset="utf-8"><style>
@font-face { font-family: Outfit; src: url(${inline("font/woff2", font)}); font-weight: 100 900 }
* { margin: 0; box-sizing: border-box }
body { width: 1280px; height: 640px; overflow: hidden; position: relative; font-family: Outfit; background: ${INK}; color: ${CREAM} }
.grid { position: absolute; inset: 0; mask-image: linear-gradient(90deg, transparent 46%, #000 68%) }
.text { position: absolute; left: 64px; top: 0; height: 640px; width: 590px; display: flex; flex-direction: column; justify-content: center }
.logo svg { display: block; width: 560px }
h1 { font-size: 46px; font-weight: 700; letter-spacing: -.012em; line-height: 1; margin-top: 46px; white-space: nowrap }
p { font-size: 28px; font-weight: 450; line-height: 1.32; margin-top: 18px; color: #c9c0d4 }
.timeline { display: flex; width: 560px; justify-content: space-between; margin-top: 38px; align-items: center }
.timeline svg { width: 37px; height: 37px; border-radius: 9px; border: 3px solid ${INK}; outline: 2px solid ${CREAM}; outline-offset: -1px; background: #9b83ff; fill: none; stroke: ${INK}; stroke-width: 3; stroke-linejoin: round; stroke-linecap: round }
.timeline .Sketch { background: #3fdac8 }
.marker { width: 7px; height: 51px; border-radius: 4px; background: ${SUN} }
.part { position: absolute; right: 42px; top: 38px; height: 564px }
</style><body>
<svg class="grid" viewBox="0 0 1280 640"><defs><pattern id="grid" width="88" height="50.8" patternUnits="userSpaceOnUse"><path d="M0 0L88 50.8M88 0L0 50.8" stroke="#2a2436" stroke-width="1.6" fill="none"/></pattern></defs><rect width="1280" height="640" fill="url(#grid)"/></svg>
<div class="text">
<div class="logo">${logo}</div>
<h1>Parametric CAD for agents</h1>
<p>Mahito makes the part. Autodesk Fusion<br>opens it with its whole timeline.</p>
<div class="timeline">${steps.join("")}<div class="marker"></div></div>
</div>
<img class="part" src="${inline("image/png", part)}">`;
}
