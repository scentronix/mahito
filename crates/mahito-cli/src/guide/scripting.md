# Writing scripts

A script is the body of an async JavaScript function. What it returns comes back as JSON.

```js
const sketch = root.sketches.add(root.xYConstructionPlane)
sketch.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(mm(40), mm(25), 0))
const extrudes = root.features.extrudeFeatures
const input = extrudes.createInput(sketch.profiles.item(0), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
input.setDistanceExtent(false, value("6 mm"))
const body = extrudes.add(input).bodies.item(0)
body.name = "plate"
return { body, volume: body.volume }
```

## What is there

| Name | What it is |
| --- | --- |
| `root`, `design`, `doc`, `app` | The root component, the design, its document, the application. |
| `adsk.core`, `adsk.fusion` | The API's classes, static methods and enumerations. |
| `point(x, y, z)`, `vector(x, y, z)` | `Point3D.create` and `Vector3D.create`. |
| `value(v)` | A `ValueInput`: a number is centimetres or radians, text is an expression (`"6 mm"`, `"width / 2"`). |
| `collection([a, b])` | An `ObjectCollection` with these in it. |
| `mm(v)`, `inches(v)`, `deg(v)` | Into centimetres and radians. |
| `ma.params` | What the run was given with `--param`. |
| `ma.inspect({ what: ["bodies"] })`, `ma.measure()` | The reports of the commands with those names. |
| `ma.interference()` | The bodies that overlap and those that are screwed together, two by two, as the command answers it. |
| `ma.clearance(one, two)` | The smallest distance between two bodies, occurrences or their names (`"lid:1/Body1"`, `"lid:1"`). |
| `ma.threads()` | What each thread is, how wide it makes its cylinder and where it is. |
| `ma.construction()` | The planes, axes and points made for the design, and where each is. |
| `ma.describe(x)` | The members of an object, or what the API says about a name. |
| `console.log(...)` | Goes into `logs`. |
| `ui`, `cam`, `adsk.cam` | Only in Fusion; `null` or missing without it. |

## The API from JavaScript

It is the object model of Fusion's Python API, with the same names, odd capitals included:
`xYConstructionPlane`, `bRepBodies`. A wrong name is an error that suggests the right one.

- **Collections** have `count` and `item(i)`, and also do what JavaScript expects:
  `for (const body of root.bRepBodies)`, `bodies[0]`, `bodies["plate"]`, `bodies.map(b => b.name)`,
  `bodies.toArray()`.
- **Lists** are arrays both ways: `input.participantBodies = [body]`.
- **Optional arguments** can be left off, or named in an object at the end:
  `sketches.add(plane, { occurrenceForCreation: occurrence })`.
- **Several results** come as an array: `const [ok, normal] = face.evaluator.getNormalAtPoint(face.pointOnFace)`.
- **The same thing twice** is two objects in JavaScript: compare with `a.equals(b)`, not `===`.
- Nothing is asynchronous, and there are no events and no dialogs.

## Sharing code between scripts

A script can import `.js`, `.mjs` and `.json` files from the project folder:

```js
import { hole, M3 } from "./lib/holes.js"
import sizes from "./lib/sizes.json"
```

```js
// lib/holes.js
export const M3 = { through: "3.4 mm", head: "5.5 mm" }
export function hole(sketch, at, size) { /* ... */ }
```

- **The path** starts with `./` or `../`. In a script it is taken from the project folder, also when the
  script is a file in another folder; in an imported file it is taken from the folder of that file.
- **`import ... from`** goes before everything else in a script. Further down there is
  `await import("./lib/holes.js")`.
- An imported file has `root`, `mm`, `ma.params` and the rest, too. It runs once per run, exports with
  `export` instead of `return`, and cannot `await` outside a function.
- `export` in front of a declaration takes one name: for more, write `export { a, b }`.
- An imported name keeps the value it had at the import. If the file changes it later, read it from the
  whole: `import * as holes from "./lib/holes.js"`, then `holes.count`.
- Files cannot import each other in a circle, and together they may have 256 KiB.
- **In Fusion** this works when Fusion runs on the same machine as `ma`. On another one your files are
  not there, so the script has to contain what it needs.

## Picking faces, edges and profiles

**Pick by what it is or where it is, never by number.** The order of faces and edges is nobody's
promise, and it is not the same in Mahito and in Fusion.

```js
const flat = (f) => f.geometry.surfaceType === adsk.core.SurfaceTypes.PlaneSurfaceType
const top = body.faces.toArray().filter(flat).sort((a, b) => b.pointOnFace.z - a.pointOnFace.z)[0]
```

The same goes for profiles as soon as a sketch has more than one: take the smallest, or the one
around a point (`profile.areaProperties()` has its area and centroid). A sketch on a face brings the
face's edges along, so it has a profile outside your circle as well as the one inside.

`feature.startFaces`, `endFaces` and `sideFaces` are the safest of all, where they apply.

## Directions

- An extrusion's positive direction is its sketch's normal. For a sketch on a face that is outwards:
  cut into the body with a negative distance.
- **All the way through** is `input.setAllExtent(adsk.fusion.ExtentDirections.NegativeExtentDirection)`,
  or `PositiveExtentDirection`; both ways it is `setTwoSidesExtent` with two
  `ThroughAllExtentDefinition`s. `SymmetricExtentDirection` looks right and is not: Fusion cuts one
  way only, without a word. Mahito refuses it.
- A partial revolution starts towards the sketch's normal, whichever way its axis was drawn.
- `sketch.modelToSketchSpace(p)` turns a point of the model into one of the sketch. On the origin's
  XZ plane, the sketch's y is the model's -Z. On a face, the axes depend on how the face was made.

## Materials

Everything is made of steel until a script says otherwise. `ma inspect materials` lists what there is.

```js
const library = app.materialLibraries.itemByName("Mahito").materials
body.material = library.itemByName("PLA")                    // one body
lid.component.material = library.itemByName("Aluminium")     // all bodies in it, and those still to come
const resin = design.materials.addByCopy(body.material, "Resin")   // one of your own
resin.materialProperties.itemById("structural_Density").value = 1180   // kg/m³, for all that is made of it
```

`physicalProperties.mass` is in kilograms. Fusion has other libraries and not this one: what is to run
there too makes its own from `design.materials.item(0)`.

## Habits that pay off

- **Parameters first.** `design.userParameters.add("width", value("40 mm"), "mm", "")`, then
  `"width"` in expressions. That is what makes the design worth handing over.
- **Constrain sketches** with dimensions that name parameters, not only with the points you drew.
  A redundant constraint is refused, in Fusion too.
- **Name what you make**: `body.name = "plate"`. Later scripts find it by that name. If something else
  has the name, it becomes `plate (1)`, as in Fusion.
- **One change per run.** One that fails costs nothing; a large one that is half right is hard to mend.
- **In an assembly**, pick faces through the occurrence (`occurrence.bRepBodies`): that is where they
  are in the assembly, which joints need. `ma.interference()` tells whether parts are in each other's way.

## When it fails

The error has a `code`, a `message`, the script's `line` and often the `member` that failed. With a
`file`, the line is in that imported file.
Everything the script did is taken back. `first_error` is the first call that failed even if the
script caught it, so an error that was swallowed still shows.

`NO_MEMBER` suggests a name. `TYPE_ERROR` lists what the call takes. `MODEL_ERROR` says what is wrong
with the geometry. `NEEDS_FUSION` means that Mahito's own modeller does not do this. The rest is in
`ma guide errors`.
