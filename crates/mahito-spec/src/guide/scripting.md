# Writing scripts

A script is the body of an async JavaScript function. It runs inside Fusion against the session's
document, and what it returns comes back as JSON.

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

## What is in scope

| Name | What it is |
| --- | --- |
| `app`, `ui` | Fusion's `Application` and `UserInterface`. |
| `doc`, `design`, `root` | The session's document, its `Design`, and the design's root component. |
| `cam` | The document's `CAM` product, or `null` until `cam enable` has run. See `ma guide cam`. |
| `adsk.core`, `adsk.fusion`, `adsk.cam` | The API's namespaces: classes, static methods, enums. |
| `point(x, y, z)`, `vector(x, y, z)` | `Point3D.create` and `Vector3D.create`. |
| `value(v)` | A `ValueInput`: a number is centimetres or radians, a string is an expression (`"6 mm"`, `"width / 2"`). |
| `collection([a, b])` | An `ObjectCollection` holding the given objects. |
| `mm(v)`, `inches(v)`, `deg(v)` | Convert to Fusion's units (centimetres, radians). |
| `ma.params` | The parameters the run was given; an empty object when it was given none. |
| `ma.inspect({what: [...]})` | The same report as the `inspect` command. |
| `ma.describe(x)` | Members of a Fusion object, or the API documentation for a name. |
| `console.log(...)` | Collected into the run's `logs`. |

## Fusion's API from JavaScript

It is the same object model as Fusion's Python API, with the same names. Whatever the API
reference says about `adsk.fusion.Sketches.add` holds here.

- **Units**: lengths are centimetres, angles are radians. Always. `mm(40)` gives 4.
- **Names** follow the Python API exactly, including its odd capitals: `xYConstructionPlane`,
  `bRepBodies`, `sketchCurves.sketchLines`. A wrong name is an error that suggests the right one.
- **Enums** live under their namespace: `adsk.fusion.FeatureOperations.CutFeatureOperation`.
- **Collections** have `count` and `item(i)` as in the API, and also work as JavaScript expects:
  `for (const body of root.bRepBodies)`, `bodies[0]`, `bodies["plate"]` (by name, where the
  collection has `itemByName`), `bodies.length`, `bodies.map(b => b.name)`, `bodies.toArray()`.
- **Lists** are arrays both ways: where the API returns a plain list (`root.allJoints`, a tool
  query's results) the script gets an array, and an array is what a list parameter takes
  (`setupInput.models = [body]`).
- **Optional arguments** can be left off, or given by name in a final object:
  `sketches.add(plane, { occurrenceForCreation: occurrence })`.
- **Methods with several outputs** return an array, as they return a tuple in Python:
  `const [ok, origin, direction] = line.getData()`.
- **Identity**: two references to the same Fusion entity are different JavaScript objects.
  Compare with `a.equals(b)`, not `===`.
- **Whole numbers and decimals**: a parameter Fusion declares as an integer needs a whole number.
- **Nothing is asynchronous.** `await` is allowed and never needed.
- **No events, no dialogs.** A script computes and returns; it does not wait for the person.

## What a run returns

```json
{
  "ok": true,
  "result": { "body": { "$type": "adsk.fusion.BRepBody", "name": "plate" }, "volume": 6 },
  "logs": [],
  "changed": { "bodies": "+1", "sketches": "+1", "timeline": "+2" },
  "issues": []
}
```

A Fusion object in the result becomes `{ "$type", "name" }`. Return numbers, strings and plain
objects for anything you want to read back in full.

## When it fails

The run's `error` has a `code`, a `message`, the script `line`, and usually the `member` that
failed. Every change the script made is rolled back. `first_error` is the first failed call into
Fusion even if the script caught it, so swallowing an error does not hide it.

- `NO_MEMBER`: the name does not exist on that type. The message suggests the closest one.
- `TYPE_ERROR`: Fusion refused the arguments. The hint lists the parameters it takes; `describe`
  the method for their types.
- `FUSION_ERROR`: Fusion could not do the operation (no profile, a fillet too large, ...). The
  message is Fusion's own.
- `DENIED`, `OUTSIDE_PROJECT`: see `ma guide confinement`.

## Habits that pay off

- Name what you make (`body.name = ...`, `sketch.name = ...`): later scripts find things by name.
- Drive dimensions from user parameters when the person will want to change them:
  `design.userParameters.add("width", value("40 mm"), "mm", "plate width")`, then use `"width"`
  in expressions.
- One coherent change per run. A failed run costs nothing, a half-right giant one is hard to fix.
- Check `issues` after every run: a feature can compute with a warning and still be wrong.
- In an assembly, reach geometry through the occurrence (`occurrence.bRepBodies`), not the
  component: that is the geometry in the assembly's space, which joints and measurements need.
  An occurrence's own `boundingBox` is stale until the run ends; a body's is not.
- Not sure a member exists? `ma.describe(root.features)` lists what is there.
