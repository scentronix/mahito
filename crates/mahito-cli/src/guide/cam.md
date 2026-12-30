# Manufacturing

This is Fusion's, so all of it is `ma fusion ...`. Scripts build setups and operations through the
API, as steps that can be undone. Four things a script cannot do have commands of their own.

1. `ma fusion cam enable`, once per document. A design has no manufacturing data until then, and
   `cam` is `null` in scripts.
2. `ma fusion run`: a script that makes a setup, picks tools and adds operations. `cam` is the
   document's `adsk.cam.CAM`.
3. `ma fusion cam generate` computes the toolpaths and waits. It answers with the state of each,
   Fusion's warning or error for it, and the machining time.
   Then look at them: `ma fusion preview --setup top` takes a picture of a setup's toolpaths, on the
   part as it is after them, and `--operation "face top"` of one. The cuts are blue, the links between
   them yellow and the ramps red. An operation without a valid toolpath is not in the picture: the
   answer lists it as `left_out`.
4. `ma fusion cam post <post>` writes a setup's NC code into the project folder.
   `ma fusion cam posts <word>` searches the post processors.

`ma fusion inspect cam` shows setups, operations and programs at any time.

## Things to know

- **A script cannot compute toolpaths**: they compute after its command has ended. It is refused
  `generateToolpath`, and `cam generate` does it.
- **Undo covers this too.** `cam generate` is a step of its own: one `undo` takes the toolpaths back,
  the next the script before it.
- **Parameters are expressions**, as text: `"1 mm"`, `"0.75 * tool_diameter"`. A choice is a quoted
  word within the text: `"'climb'"`. `input.parameters.toArray().map(p => p.name)` lists them.
- **Strategies** have Fusion's internal names: `face`, `adaptive`, `contour2d`, `pocket2d`, `drill`,
  `parallel`. `setup.operations.compatibleStrategies` lists what a setup takes.
- **Names** are Fusion's to settle. No two operations of a document share one, and no two setups: a
  second `face` becomes `face (2)`, one that is renamed to `face` becomes `face1`, and a second setup
  `top` becomes `top1`. Read the name back.
- **Tools** come from libraries; Fusion's samples are under `systemlibraryroot://Samples/`. Reading
  one is free, changing one needs the `libraries` capability.

## A milling setup, a tool from the library and a facing operation

```js
const body = root.bRepBodies.itemByName("plate")
const setupInput = cam.setups.createInput(adsk.cam.OperationTypes.MillingOperation)
setupInput.models = [body]
const setup = cam.setups.add(setupInput)
setup.name = "top"
setup.parameters.itemByName("job_stockOffsetTop").expression = "1 mm"

const libraries = adsk.cam.CAMManager.get().libraryManager.toolLibraries
const library = libraries.toolLibraryAtURL(adsk.core.URL.create("systemlibraryroot://Samples/Milling Tools (Metric).json"))
const query = library.createQuery()
query.criteria.add("tool_type", value("face mill"))
const tool = query.execute()[0].tool

const input = setup.operations.createInput("face")
input.tool = tool
input.displayName = "face top"
input.parameters.itemByName("stepover").expression = "0.75 * tool_diameter"
const operation = setup.operations.add(input)
return { setup: setup.name, operation: operation.name, tool: tool.parameters.itemByName("tool_description").value.value }
```

## A hole to drill, told by its face

```js
const setup = cam.setups.itemByName("top")
const body = root.bRepBodies.itemByName("plate")
const hole = body.faces.toArray().find(face => face.geometry.surfaceType === adsk.core.SurfaceTypes.CylinderSurfaceType)
const diameter = hole.geometry.radius * 2 // centimetres

const libraries = adsk.cam.CAMManager.get().libraryManager.toolLibraries
const library = libraries.toolLibraryAtURL(adsk.core.URL.create("systemlibraryroot://Samples/Hole Making Tools (Metric).json"))
const query = library.createQuery()
query.criteria.add("tool_type", value("drill"))
query.criteria.add("tool_diameter.min", value(diameter - 0.0001))
query.criteria.add("tool_diameter.max", value(diameter + 0.0001))
const found = query.execute()
if (found.length === 0) throw new Error(`no ${diameter * 10} mm drill in the library`)

const input = setup.operations.createInput("drill")
input.tool = found[0].tool
input.displayName = "drill hole"
input.parameters.itemByName("holeFaces").value.value = [hole]
const operation = setup.operations.add(input)
return { hole_mm: diameter * 10, operation: operation.name }
```

An operation that lacks something is made all the same, and `cam generate` is where it shows. Without
the `holeFaces` line it answers `"error": "Hole Faces: No faces selected for drill operation."`
